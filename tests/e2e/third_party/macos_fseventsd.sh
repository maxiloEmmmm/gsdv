#!/bin/sh
# macOS 文件事件诊断。直接运行看实时指标，watch -p -n 10 -d -x ./macos_fseventsd.sh 可持续刷新。
# trace 看线程，heap 看堆，history 看日志。report 汇总四项，耗时扫描只做一次。
set -eu
export LC_ALL=C
exec /usr/bin/python3 -I -B -u - "$@" <<'PY'
import argparse
import collections
import ctypes
import datetime as dt
import math
import os
import re
import struct
import subprocess as sp
import sys
import time

MIB = 1024 ** 2
LOG_DIR = "/System/Volumes/Data/.fseventsd"
SUDO = [] if os.geteuid() == 0 else ["/usr/bin/sudo", "--"]


# 读取原生命令输出。示例：vm_stat -> 多行计数器。
def read(*args):
    return sp.check_output(args, text=True, errors="replace")


# 每轮重新定位服务。示例：重启后 -> 新 PID。
def daemon():
    return read("/usr/bin/pgrep", "-x", "fseventsd").strip().splitlines()[0]


# 将 ps 的累计 CPU 时间转成秒。示例：61:01.25 -> 3661.25。
def seconds(value):
    days, _, clock = value.rpartition("-")
    total = 0
    for part in clock.split(":"):
        total = total * 60 + float(part)
    return int(days or 0) * 86400 + total


# 一次读取进程表、换页和系统事件序号。示例：两份快照 -> 可计算窗口速率。
def snapshot():
    processes = {}
    for line in read("/bin/ps", "-Aco", "pid=,rss=,time=,comm=").splitlines():
        pid, rss, cpu, name = line.split(None, 3)
        processes[pid] = (name, int(rss), seconds(cpu))
    vm = read("/usr/bin/vm_stat")
    page = int(re.search(r"page size of (\d+)", vm)[1])
    pages = dict(re.findall(r"^([^:\n]+):\s+(\d+)", vm, re.M))
    swap = [int(pages[k]) * page / MIB for k in ("Swapins", "Swapouts")]
    # 只读当前序号，不创建文件监听器。
    event_id = ctypes.CDLL("/System/Library/Frameworks/CoreServices.framework/CoreServices").FSEventsGetCurrentEventId
    event_id.restype = ctypes.c_uint64
    return processes, swap, event_id(), time.monotonic()


# 按实际间隔计算，不把累计换页或 ps 长期平均值当作当前速率。示例：2 秒用 1 秒 CPU -> 50%。
def live(pid, fast):
    before, old_swap, old_id, start = snapshot()
    if not fast:
        # top 首轮 CPU 无效，只取内存列。内存映射遍历和共享库统计都关闭。
        top = read("/usr/bin/top", "-l", "1", "-F", "-R", "-pid", pid, "-stats", "pid,mem,cmprs")
    time.sleep(max(0, 2 - (time.monotonic() - start)))
    after, swap, new_id, end = snapshot()
    elapsed = end - start
    if pid not in before or pid not in after or daemon() != pid:
        raise RuntimeError("采样期间服务已切换，本轮数据作废")
    print(f"{dt.datetime.now():%F %T}  |  {elapsed:.2f} s  |  CPU 100% = 1 logical core")
    print("RAM %.1f GiB  |  Swap" % (int(read("/usr/sbin/sysctl", "-n", "hw.memsize")) / 1024**3),
          read("/usr/sbin/sysctl", "-n", "vm.swapusage").partition("(encrypted)")[0].strip())
    rates = [(b - a) / elapsed for a, b in zip(old_swap, swap)]
    print("System swap  IN %8.1f  OUT %8.1f MiB/s" % tuple(rates))
    print("System FSEvent ID delta/s %8.1f" % ((new_id - old_id) / elapsed))
    if not fast:
        row = re.search(rf"^\s*{pid}\s+(\S+)\s+(\S+)", top, re.M)
        print(f"fseventsd    top MEM {row[1]}   CMPRS {row[2]}   (do not add to RSS)" if row else "top MEM unavailable")
    rows = []
    for key, (name, rss, cpu) in after.items():
        if key in before and before[key][0] == name and cpu >= before[key][2]:
            rows.append(((cpu - before[key][2]) * 100 / elapsed, key, rss, name))
    print("\n    PID     CPU %     RSS MiB   Process")
    for cpu, key, rss, name in sorted(rows, key=lambda r: (r[1] != pid, -r[0]))[:8]:
        print(f"{key:>7}   {cpu:7.1f}  {rss/1024:10.1f}   {name[:40]}")


# 同一 PID 的采样和分页按线程编号关联。示例：829 -> notify 的 PgIn[S] 请求字节。
def trace(pid):
    print("\n线程采样 3 秒，随后跟踪该进程 6 秒")
    report = read(*SUDO, "/usr/bin/sample", pid, "3", "15", "-file", "/dev/stdout")
    names = dict(re.findall(r"Thread_(\d+): (com\.apple\.fseventsd\.\S+)", report))
    for line in report.splitlines():
        if line.startswith("Physical footprint"):
            print(line)
    print("Client PIDs", " ".join(sorted(set(re.findall(r"fseventsd\.client\.(\d+)", report)))) or "n/a")
    hot = report.partition("Sort by top of stack")[2].partition("Binary Images:")[0]
    print("Top stacks (all threads, including waits)")
    print("\n".join(hot.splitlines()[1:10]) or "n/a")
    if daemon() != pid:
        raise RuntimeError("服务已切换，请重新采样")
    counts, sizes = collections.Counter(), collections.Counter()
    start = time.monotonic()
    with sp.Popen(SUDO + ["/usr/bin/fs_usage", "-w", "-f", "filesys", "-t", "6", pid],
                  stdout=sp.PIPE, text=True, errors="replace") as proc:
        for line in proc.stdout:
            hit = re.search(r"PgIn\[S\].*?B=0x([0-9a-fA-F]+).*?fseventsd\.(\d+)\s*$", line)
            if hit:
                counts[hit[2]] += 1
                sizes[hit[2]] += int(hit[1], 16)
        if proc.wait():
            raise RuntimeError("fs_usage 采样失败")
    print(f"PgIn[S] requested bytes over {time.monotonic()-start:.2f}s")
    for tid, size in sizes.most_common():
        print(f"TID {tid}  {names.get(tid, 'unknown')}  {counts[tid]} requests  {size/MIB:.1f} MiB")
    if not sizes:
        print("未捕获匹配的 PgIn[S] 记录")


# 单独执行高开销内存扫描。示例：PathStringZone -> 分配数和字节数。
def heap(pid):
    print("\nvmmap 会暂时影响服务响应，大堆可能耗时数十秒")
    report = read(*SUDO, "/usr/bin/vmmap", "-summary", pid)
    for line in report.splitlines():
        if line.startswith(("Physical footprint", "Writable regions:")):
            print(line)
    zones = report.partition("\nMALLOC ZONE")[2]
    if not zones:
        raise RuntimeError("vmmap 未返回分配区统计")
    print("Zone                          Allocations      Allocated   Resident  Swapped")
    for line in zones.splitlines():
        fields = line.split()
        if len(fields) >= 7 and fields[5].isdigit():
            zone = fields[0].split("_0x")[0]
            print(f"{zone:<28}{int(fields[5]):13,d} {fields[6]:>14} {fields[2]:>10} {fields[4]:>8}")


# 只输出目录类别，未识别的路径统一汇总。示例：gsdv/.claude/cargo-build-xx -> cargo-build。
def category(path):
    if b"/gsdv/.claude/cargo-build" in path:
        return "gsdv/.claude/cargo-build*"
    if b"/gsdv/.claude/worktrees/" in path:
        return "gsdv/.claude/worktrees"
    if b"/gsdv/target/" in path:
        return "gsdv/target"
    if b"/.cache/gsdv-work/" in path:
        return "gsdv-work/nmk-154/exp-F2" if b"/nmk-154/exp-F2/" in path else "gsdv-work/other"
    for key in (b"/.git/", b"/.codex/", b"/.claude/", b"/target/", b"/.cargo/", b"/Caches/", b"/.venv/"):
        if key in path:
            return key.decode()
    return "private/var/folders" if path.startswith(b"private/var/folders/") else "other"


# 按页校验再合并，避免残缺记录污染结果。示例：3SLD -> 路径后跳过 24 字节。
def pages(stream, counts):
    while True:
        header = stream.read(12)
        if not header:
            return
        magic, length = struct.unpack("<4s4xI", header)
        step = {b"1SLD": 12, b"2SLD": 20, b"3SLD": 24}.get(magic)
        if not step or not 12 <= length <= 16 * MIB:
            raise ValueError("无法识别日志页，停止统计")
        data = stream.read(length - 12)
        if len(data) != length - 12:
            raise ValueError("日志页不完整")
        pos = 0
        while pos < len(data):
            end = data.index(b"\0", pos)
            if end + 1 + step > len(data):
                raise ValueError("日志记录越界")
            counts[category(data[pos:end])] += 1
            pos = end + 1 + step


# 根据日志文件落盘时间取窗口，限制每次解压的参数数量。示例：--hours 1 -> 最近一小时已落盘记录。
def history(hours, stride):
    end = dt.datetime.now()
    try:
        start = end - dt.timedelta(hours=hours)
    except OverflowError:
        raise ValueError("时间窗超出可表示的日期范围") from None
    files = []
    listing = read(*SUDO, "/bin/ls", "-lTt", LOG_DIR)
    for line in listing.splitlines():
        fields = line.split()
        if len(fields) != 10 or not re.fullmatch("[0-9a-fA-F]{16}", fields[-1]):
            continue
        stamp = dt.datetime.strptime(" ".join(fields[5:9]), "%b %d %H:%M:%S %Y")
        if start <= stamp <= end:
            files.append(LOG_DIR + "/" + fields[-1])
    chosen = files[::stride]
    print(f"\n日志落盘时间 {start:%F %T} 至 {end:%F %T}  选取 {len(chosen)}/{len(files)} 个文件，步长 {stride}")
    counts = collections.Counter()
    for i in range(0, len(chosen), 64):
        cmd = SUDO + ["/usr/bin/gzip", "-cd"] + chosen[i:i+64]
        with sp.Popen(cmd, stdout=sp.PIPE) as proc:
            pages(proc.stdout, counts)
            if proc.wait():
                raise RuntimeError("解压失败，未输出不完整统计")
    total = sum(counts.values())
    print(f"共 {total} 条落盘记录，按路径分类。占比不代表进程责任或内存占比。")
    for name, count in counts.most_common():
        print(f"{count:10,d}   {count/total:6.2%}   {name}")


# watch 只调用默认模式或 fast。示例：report --hours 2 -> 实时、线程、两小时历史、堆。
def main():
    cli = argparse.ArgumentParser(prog="macos_fseventsd.sh", description="macOS FSEvents 只读诊断")
    cli.add_argument("mode", nargs="?", default="live", choices=["live","fast","trace","heap","history","report"],
                     help="live 实时，fast 跳过 top，trace 线程换页，heap 堆，history 路径，report 全部")
    cli.add_argument("--hours", type=float, default=1, help="历史时间窗，默认 1 小时")
    cli.add_argument("--stride", type=int, default=1, help="按落盘时间倒序，每 N 个文件取一个，默认全取")
    args = cli.parse_args()
    if not math.isfinite(args.hours) or args.hours <= 0 or args.stride < 1:
        cli.error("时间窗或步长无效")
    pid = daemon()
    if args.mode in ("live", "fast", "report"):
        live(pid, args.mode == "fast")
    if args.mode in ("trace", "report"):
        trace(pid)
    if args.mode in ("history", "report"):
        history(args.hours, args.stride)
    if args.mode in ("heap", "report"):
        if daemon() != pid:
            raise RuntimeError("服务已切换，请重新采样")
        heap(pid)


try:
    main()
except KeyboardInterrupt:
    sys.exit(130)
except (OSError, RuntimeError, ValueError, sp.CalledProcessError, struct.error) as error:
    sys.exit(f"采集失败，{error}")
PY
