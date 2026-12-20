# 端到端脚本的收尾：停掉私有 tmux server 并等它起的每个进程（gsdv、桩 provider、它们的子进程）退出，
# 之后才删临时目录，删除不限时（重负载下删得慢不是失败，删的时候也不会再有进程往里写）。
# 进程按「pid + 启动时间」认，pid 被别的进程复用时不会误等、也不会误杀。
# 示例：require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')
#       E2eCleanup.stop_tmux(socket); E2eCleanup.remove_dir(tmp)
require 'fileutils'
require 'open3'

module E2eCleanup
  module_function

  # 本机所有进程：pid -> [ppid, 启动时间]。
  # 示例：processes -> {123 => [1, "Tue Dec 15 23:46:58 2026"], …}
  def processes
    out, status = Open3.capture2('ps', '-A', '-o', 'pid=,ppid=,lstart=')
    raise "ps failed: #{status}" unless status.success?
    out.lines.to_h do |line|
      pid, ppid, started = line.strip.split(' ', 3)
      [pid.to_i, [ppid.to_i, started]]
    end
  end

  # root 及其全部后代，每个是 [pid, 启动时间]；root 不在时为空。
  # 示例：tree(4100) -> [[4100, "Tue …"], [4102, "Tue …"]]（tmux server 与它的 pane 进程）。
  def tree(root)
    table = processes
    return [] unless table.key?(root)
    found = [root]
    found.each { |pid| table.each { |child, (ppid, _)| found << child if ppid == pid && !found.include?(child) } }
    found.map { |pid| [pid, table[pid][1]] }
  end

  # 认领一批 pid（不是 tmux 下的，例如脱离出去的孙进程），记下当前启动时间；已不在的略过。
  # 示例：claim([4200, 999999]) -> [[4200, "Tue …"]]
  def claim(pids)
    table = processes
    pids.filter_map { |pid| [pid, table[pid][1]] if table.key?(pid) }
  end

  # 等这些进程都退出（同 pid 换了启动时间算已退出），不限时；脚本自己的子进程顺手回收（僵尸也在 ps 里）。
  # 等了 30 秒还有的打印一次名单便于排查。示例：wait_exited([[4100, "Tue …"]]) -> nil（4100 退出后返回）。
  def wait_exited(procs)
    started = Process.clock_gettime(Process::CLOCK_MONOTONIC)
    told = false
    loop do
      procs.each { |pid, _| Process.wait(pid, Process::WNOHANG) rescue nil }
      table = processes
      alive = procs.select { |pid, at| table.dig(pid, 1) == at }
      return if alive.empty?
      if !told && Process.clock_gettime(Process::CLOCK_MONOTONIC) - started > 30
        told = true
        names = alive.map { |pid, _| "#{pid} #{Open3.capture2('ps', '-o', 'command=', '-p', pid.to_s).first.strip}" }
        warn "cleanup still waiting for: #{names.join('; ')}"
      end
      sleep 0.1
    end
  end

  # 停掉私有 tmux server（-L socket）并等它与它下面的每个进程退出；server 不在时直接返回。
  # 示例：stop_tmux('gsdv-nmk-multirepo-4242') -> nil（gsdv 与桩 provider 都已退出）。
  def stop_tmux(socket)
    out, _, status = Open3.capture3('tmux', '-L', socket, 'display-message', '-p', '#{pid}')
    procs = status.success? ? tree(out.to_i) : []
    system('tmux', '-L', socket, 'kill-server', out: File::NULL, err: File::NULL)
    wait_exited(procs)
  end

  # 用 SIGKILL 结束认领过的进程（claim 的结果）并等它们退出；只杀 pid 与启动时间都对得上的，
  # 早已退出、pid 被别人复用的不动。示例：kill_and_wait([[4200, "Tue …"]]) -> nil
  def kill_and_wait(procs)
    table = processes
    procs.each { |pid, at| (Process.kill('KILL', pid) rescue nil) if table.dig(pid, 1) == at }
    wait_exited(procs)
  end

  # 删除临时目录，不限时；调用前进程都已退出，没人再往里写。
  # 示例：remove_dir('/tmp/gmr20261215-1-abc') -> nil
  def remove_dir(dir)
    agent_files(dir)
    FileUtils.remove_entry_secure(dir) if File.exist?(dir)
  end

  # gsdv 给 agent 的消息文件在 /tmp/gsdv/<工作区哈希>/；哈希与 store 下 nmk/<哈希> 同名，
  # 测试的临时工作区以后不会再被 gsdv 清理，随临时目录一起删。
  # 示例：agent_files('/tmp/gmr…') 发现 …/nmk/3f2a0c1d2e3f4a5b -> 删 /tmp/gsdv/3f2a0c1d2e3f4a5b
  def agent_files(dir)
    Dir.glob(File.join(dir, '**', 'nmk', '*')).each do |path|
      name = File.basename(path)
      next unless File.directory?(path) && name.match?(/\A\h{16}\z/)
      FileUtils.rm_rf(File.join('/tmp/gsdv', name))
    end
  end
end
