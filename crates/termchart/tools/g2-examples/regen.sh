#!/usr/bin/env bash
# 重新生成 G2 验收语料（不进 git）：官网示例 spec、集成测试 spec 与快照、图片缓存。
# 输出放在持久目录 $GSDV_G2_WORK（默认 ~/.cache/gsdv-work/g2；macOS 会清理 /tmp）。
# 每一步的输出已存在时跳过；某一步真正执行后，后面的步骤也重做（输入变了）。
#
#   regen.sh                 补齐缺的步骤（已有缓存时什么都不做）
#   regen.sh --force         全部重做
#   regen.sh --force resolve 只重做 resolve 及其后续（inventory、images）
set -euo pipefail

usage() {
  cat <<'EOF'
用法：regen.sh [--force] [步骤 ...]

把 G2 验收语料生成到 $GSDV_G2_WORK（默认 ~/.cache/gsdv-work/g2）。已有输出的步骤跳过；
某步执行后，排在它后面的选中步骤都重做。--force：重做选中的步骤（不写步骤 = 全部）。

步骤（按顺序）：
  clone      浅克隆 G2 到 g2/，固定在 $G2_COMMIT（默认 3c36eefd2a15dd8b8603e8b545f1eb001c9ac0b5）
  deps       工具副本 + npm 依赖到 harness/，@antv/g2-extension-ava@0.2.0 到 g2-ava/
  capture    run.mjs：捕获官网示例 options → harness/specs/
  resolve    resolve.mjs：内联远程数据（缓存 harness/data/）、回调转表达式 → harness/resolved/
  inventory  inventory.mjs → inventory.txt
  extract    extract.mjs：G2 集成测试 options → g2-tests/specs/
  tresolve   resolve.mjs 处理测试 spec → g2-tests/resolved/
  images     spec 引用的远程图片 → images/（文件名 = URL 非字母数字换成 _，TERMCHART_IMAGE_CACHE 用）

工具源码（g2-examples/*.mjs、mocks/、package.json 与 eguichart/tools/g2-tests/extract.mjs）每次都同步到
harness/；源码变了不会自动重跑，需要时用 --force capture / extract。
需要 git、node、npm、curl；不启动浏览器。
EOF
}

TOOLS=$(cd "$(dirname "$0")" && pwd)
EXTRACT="$TOOLS/../../../eguichart/tools/g2-tests/extract.mjs"
G2W=${GSDV_G2_WORK:-$HOME/.cache/gsdv-work/g2}
G2_COMMIT=${G2_COMMIT:-3c36eefd2a15dd8b8603e8b545f1eb001c9ac0b5}
AVA_VERSION=0.2.0
ALL=(clone deps capture resolve inventory extract tresolve images)

force=0
selected=()
for a in "$@"; do
  case "$a" in
    -h | --help) usage; exit 0 ;;
    --force) force=1 ;;
    *)
      [[ " ${ALL[*]} " == *" $a "* ]] || { echo "未知步骤：$a" >&2; usage >&2; exit 2; }
      selected+=("$a")
      ;;
  esac
done
[ ${#selected[@]} -gt 0 ] || selected=("${ALL[@]}")

mkdir -p "$G2W"
# 某一步执行过之后，后面的步骤输入已变，一律重做。
ran=0

# 目录里有没有 *.json（判断某一步的输出是否已存在）。
has_json() { [ -d "$1" ] && [ -n "$(find "$1" -maxdepth 1 -name '*.json' -print -quit)" ]; }

# want <步骤> <输出已存在?>：返回 0 表示要执行这一步。
want() {
  local step=$1 done=$2
  [[ " ${selected[*]} " == *" $step "* ]] || return 1
  if [ "$force" = 1 ] || [ "$ran" = 1 ] || [ "$done" != 1 ]; then
    echo "== $step"
    ran=1
    return 0
  fi
  echo "== ${step}：已有输出，跳过"
  return 1
}
exists() { if "$@"; then echo 1; else echo 0; fi; }

clone_ok() { [ "$(git -C "$G2W/g2" rev-parse HEAD 2>/dev/null)" = "$G2_COMMIT" ]; }
if want clone "$(exists clone_ok)"; then
  rm -rf "$G2W/g2"
  git init -q "$G2W/g2"
  git -C "$G2W/g2" remote add origin https://github.com/antvis/G2
  git -C "$G2W/g2" fetch -q --depth 1 origin "$G2_COMMIT"
  git -C "$G2W/g2" -c advice.detachedHead=false checkout -q FETCH_HEAD
fi

# 工具副本：resolve / extract 按脚本所在目录找 node_modules 与 jsfree.mjs，所以都放在 harness/ 里。
mkdir -p "$G2W/harness"
for f in "$TOOLS"/*.mjs "$TOOLS/package.json" "$EXTRACT"; do
  cmp -s "$f" "$G2W/harness/$(basename "$f")" || { cp "$f" "$G2W/harness/"; echo "   同步工具：$(basename "$f")"; }
done
mkdir -p "$G2W/harness/mocks"
for f in "$TOOLS"/mocks/*; do
  cmp -s "$f" "$G2W/harness/mocks/$(basename "$f")" || { cp "$f" "$G2W/harness/mocks/"; echo "   同步工具：mocks/$(basename "$f")"; }
done

deps_ok() {
  [ -d "$G2W/harness/node_modules/esbuild" ] && [ -f "$G2W/g2-ava/node_modules/@antv/g2-extension-ava/package.json" ]
}
if want deps "$(exists deps_ok)"; then
  (cd "$G2W/harness" && npm install --no-audit --no-fund)
  mkdir -p "$G2W/g2-ava"
  [ -f "$G2W/g2-ava/package.json" ] || (cd "$G2W/g2-ava" && npm init -y >/dev/null)
  (cd "$G2W/g2-ava" && npm install --ignore-scripts --no-audit --no-fund "@antv/g2-extension-ava@$AVA_VERSION")
fi

if want capture "$(exists has_json "$G2W/harness/specs")"; then
  rm -rf "$G2W/harness/specs" "$G2W/harness/build"
  (cd "$G2W/harness" && G2_REPO="$G2W/g2" G2_AVA="$G2W/g2-ava" WORK="$G2W/harness" node run.mjs)
fi

if want resolve "$(exists has_json "$G2W/harness/resolved")"; then
  rm -rf "$G2W/harness/resolved"
  mkdir -p "$G2W/harness/resolved"
  (cd "$G2W/harness" && WORK="$G2W/harness" node resolve.mjs | tail -1)
fi

if want inventory "$(exists test -s "$G2W/inventory.txt")"; then
  (cd "$G2W/harness" && WORK="$G2W/harness" node inventory.mjs) > "$G2W/inventory.txt"
fi

if want extract "$(exists has_json "$G2W/g2-tests/specs")"; then
  rm -rf "$G2W/g2-tests/specs" "$G2W/g2-tests/build"
  mkdir -p "$G2W/g2-tests/data"
  # 在本机时区下运行（与之前的提取一致；G2 快照在 Asia/Shanghai 下生成）。
  (cd "$G2W/harness" && HARNESS="$G2W/harness" G2_REPO="$G2W/g2" WORK="$G2W/g2-tests" node extract.mjs)
fi

if want tresolve "$(exists has_json "$G2W/g2-tests/resolved")"; then
  rm -rf "$G2W/g2-tests/resolved"
  mkdir -p "$G2W/g2-tests/resolved" "$G2W/g2-tests/data"
  (cd "$G2W/harness" && WORK="$G2W/g2-tests" node resolve.mjs | tail -1)
fi

# 图片：两份语料里以图片扩展名结尾或含 /afts/img/ 的地址。下载失败的（内网地址）记在 failed.txt，
# 不重试；`.done` 标记整轮完成。
if want images "$(exists test -f "$G2W/images/.done")"; then
  [ "$force" = 1 ] && rm -rf "$G2W/images"
  mkdir -p "$G2W/images"
  grep -ohrE "https?://[^\"' )]+" "$G2W/harness/resolved" "$G2W/g2-tests/resolved" | sort -u |
    grep -iE '[.](png|jpe?g|svg|gif|webp)$|/afts/img/' > "$G2W/image-urls.txt" || true
  : > "$G2W/images/failed.txt"
  while read -r u; do
    n=$(printf '%s' "$u" | LC_ALL=C sed 's/[^A-Za-z0-9]/_/g')
    [ -s "$G2W/images/$n" ] && continue
    curl -sfL --max-time 60 -o "$G2W/images/$n" "$u" || { rm -f "$G2W/images/$n"; echo "$u" >> "$G2W/images/failed.txt"; }
  done < "$G2W/image-urls.txt"
  touch "$G2W/images/.done"
fi

count() { find "$1" -maxdepth 1 -name "$2" 2>/dev/null | wc -l | tr -d ' '; }
cat <<EOF

G2 commit          $(git -C "$G2W/g2" rev-parse HEAD 2>/dev/null || echo '?')
官网示例 spec      $G2W/harness/resolved  ($(count "$G2W/harness/resolved" '*.json') 个)
  未转换的回调     $G2W/harness/unsupported.json
  能力统计         $G2W/inventory.txt
集成测试 spec      $G2W/g2-tests/resolved  ($(count "$G2W/g2-tests/resolved" '*.json') 个)
  未转换的回调     $G2W/g2-tests/unsupported.json
集成测试快照       $G2W/g2/__tests__/integration/snapshots/static
图片缓存           $G2W/images  ($(find "$G2W/images" -maxdepth 1 -type f ! -name '.*' ! -name failed.txt 2>/dev/null | wc -l | tr -d ' ') 个文件，失败 $(wc -l < "$G2W/images/failed.txt" 2>/dev/null | tr -d ' ' || echo 0) 个)
EOF
