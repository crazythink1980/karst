#!/usr/bin/env bash
# 文档一致性检查：断链、测试计数、ParseOptions 支持矩阵、workspace crate 列表。
# 退出码：0 = 全部通过；1 = 发现漂移或检查失败。
# 说明：测试计数包含 #[ignore] 测试（cargo test --list 会列出它们）。
set -euo pipefail
cd "$(dirname "$0")/.."

status=0
err() {
    echo "check-docs: ERROR: $*" >&2
    status=1
}

# 1) 相对链接目标必须存在（README.md 与 docs/**/*.md；忽略代码块/行内代码、外链与纯锚点）。
link_failures=0
while IFS= read -r file; do
    dir=$(dirname "$file")
    while IFS= read -r target; do
        [ -n "$target" ] || continue
        case "$target" in
            http://*|https://*|mailto:*|tel:*|'#'*) continue ;;
        esac
        if [ "${target#<}" != "$target" ]; then
            target=${target#<}
            target=${target%%>*}
        fi
        target=${target%%#*}
        target=$(printf '%s' "$target" | sed 's/^[[:space:]]*//;s/[[:space:]]*$//')
        [ -n "$target" ] || continue
        if [ ! -e "$dir/$target" ]; then
            err "断链：$file -> $target"
            link_failures=$((link_failures + 1))
        fi
    done < <(awk '
        /^[[:space:]]*(```|~~~)/ { fence = !fence; next }
        fence { next }
        {
            line = $0
            gsub(/`[^`]*`/, "", line)
            while (match(line, /\]\([^)]*\)/)) {
                target = substr(line, RSTART + 2, RLENGTH - 3)
                print target
                line = substr(line, RSTART + RLENGTH)
            }
        }
    ' "$file")
done < <(printf '%s\n' README.md; find docs -name '*.md' -type f | sort)

# 2) README.md / docs/README.md 中的测试计数必须与实际 cargo test --list 数量一致。
actual_tests=$( { cargo test --offline --workspace -- --list 2>/dev/null | grep -c ': test' || true; } )
for file in README.md docs/README.md; do
    count_hits=0
    while IFS= read -r value; do
        count_hits=$((count_hits + 1))
        if [ "$value" != "$actual_tests" ]; then
            err "测试计数漂移：$file 记录 $value，实际 $actual_tests"
        fi
    done < <(grep -vE '历史报告|不代表当前门禁' "$file" | grep -oE '([0-9]+) 个测试|([0-9]+) 个全绿|当前为 ([0-9]+) 个' | grep -oE '[0-9]+' || true)
    if [ "$count_hits" -eq 0 ]; then
        err "测试计数未找到：$file"
    fi
done
if [ "$actual_tests" -eq 0 ]; then
    err "无法获取实际测试数量（cargo test --list 返回 0）"
fi

# 3) MARKDOWN-EXTENSIONS.md 的支持矩阵字段必须与 ParseOptions 实际字段一致。
opts_fields=$(awk '
    /pub struct ParseOptions \{/ { in_struct = 1; next }
    in_struct && /^\}/ { in_struct = 0 }
    in_struct && /^[[:space:]]*pub [a-z0-9_]+:/ {
        line = $0
        sub(/^[[:space:]]*pub /, "", line)
        sub(/:.*/, "", line)
        print line
    }
' crates/karst-markdown/src/options.rs | sort -u)
doc_fields=$(awk '
    /^## 当前支持矩阵/ { in_section = 1; next }
    in_section && /^## / { in_section = 0 }
    in_section && /^\| *`[a-z0-9_]+` *\|/ {
        line = $0
        sub(/^\| *`/, "", line)
        sub(/`.*/, "", line)
        print line
    }
' docs/MARKDOWN-EXTENSIONS.md | sort -u)
if [ -z "$opts_fields" ]; then
    err "未从 ParseOptions 提取到字段"
fi
if ! diff <(printf '%s\n' "$opts_fields") <(printf '%s\n' "$doc_fields") >/dev/null; then
    err "ParseOptions 与 MARKDOWN-EXTENSIONS.md 支持矩阵不一致："
    diff -u <(printf '%s\n' "$opts_fields") <(printf '%s\n' "$doc_fields") >&2 || true
fi

# 4) README.md / docs/README.md 的 crate 列表必须与 workspace members 一致。
workspace_crates=$(for dir in crates/*; do
    [ -f "$dir/Cargo.toml" ] && basename "$dir"
done | sort -u)
for file in README.md docs/README.md; do
    doc_crates=$(grep -oE '`karst-[a-z0-9-]+`' "$file" | tr -d '`' | sort -u || true)
    if ! diff <(printf '%s\n' "$workspace_crates") <(printf '%s\n' "$doc_crates") >/dev/null; then
        err "$file 的 crate 列表与 workspace members 不一致："
        diff -u <(printf '%s\n' "$workspace_crates") <(printf '%s\n' "$doc_crates") >&2 || true
    fi
done

if [ "$status" -ne 0 ]; then
    echo "check-docs: FAILED" >&2
    exit 1
fi
echo "check-docs: OK (links, tests=$actual_tests, ParseOptions=$(printf '%s\n' "$opts_fields" | wc -l | tr -d ' '), crates=$(printf '%s\n' "$workspace_crates" | wc -l | tr -d ' '))"
