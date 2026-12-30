"""Preview a Smooth upstream merge without touching the index or working tree."""

import argparse
from pathlib import Path
import subprocess
import sys
import tomllib


ROOT = Path(__file__).resolve().parents[1]


def git(*args, allowed=(0,)):
    proc = subprocess.run(
        ["git", "--no-optional-locks", *args], cwd=ROOT, capture_output=True,
        encoding="utf-8", errors="replace",
    )
    if proc.returncode not in allowed:
        raise RuntimeError(proc.stderr.strip() or f"git {args[0]} 失败，退出码 {proc.returncode}")
    return proc


def commit(ref):
    resolved = git("rev-parse", "--verify", "--quiet", "--end-of-options", ref + "^{commit}", allowed=(0, 1))
    if resolved.returncode:
        raise RuntimeError(f"找不到提交 {ref}，请检查分支名或先获取上游。")
    return resolved.stdout.strip()


def version(sha):
    manifest = git("show", f"{sha}:Cargo.toml").stdout
    return tomllib.loads(manifest)["workspace"]["package"]["version"]


def changes(base, tip):
    names = git("diff", "--name-only", "--no-renames", "-z", base, tip).stdout
    return set(filter(None, names.split("\0")))


def preview(local, upstream):
    # Exit 1 is a merge with conflicts. Other failures must never look like a clean merge.
    result = git("merge-tree", "--write-tree", "--name-only", "--no-messages", "-z",
                 local, upstream, allowed=(0, 1))
    tree, *paths = result.stdout.split("\0")
    conflicts = sorted(set(filter(None, paths)))
    if not tree or bool(result.returncode) != bool(conflicts):
        raise RuntimeError("无法解析 git merge-tree 的结果，请检查 Git 版本和仓库状态。")
    return conflicts


def main():
    parser = argparse.ArgumentParser(description="检查 Smooth 的上游更新及合并冲突，仅比较已提交的代码。")
    parser.add_argument("--offline", action="store_true", help="使用本地已有的 Git 引用，跳过网络请求")
    parser.add_argument("--base", default="HEAD", help="定制版分支或提交，默认 HEAD")
    parser.add_argument("--target", default="upstream/main", help="上游分支或提交，默认 upstream/main")
    parser.add_argument("--all", action="store_true", help="列出全部新增提交和变更文件")
    args = parser.parse_args()
    if not args.offline:
        git("fetch", "--no-tags", "--no-write-fetch-head", "upstream",
            "+refs/heads/main:refs/remotes/upstream/main")
    else:
        print("离线检查，未查询远端。")
    local, upstream = commit(args.base), commit(args.target)
    branch = git("branch", "--show-current").stdout.strip()
    name = (branch or "HEAD") if args.base == "HEAD" else args.base
    print(f"定制版  {name}  {version(local)}  {local[:10]}")
    print(f"对比端  {args.target}  {version(upstream)}  {upstream[:10]}")
    if git("status", "--porcelain").stdout:
        print("工作区有未提交的内容，本次预览未计入。")
    common = git("merge-base", local, upstream).stdout.strip()
    ahead, behind = git("rev-list", "--left-right", "--count", f"{local}...{upstream}").stdout.split()
    print(f"共同基点 {common[:10]}，定制侧独有 {ahead} 个提交，上游待合入 {behind} 个提交。")
    incoming = changes(common, upstream)
    overlap = changes(common, local) & incoming
    if int(behind):
        print(f"\n上游更新（{len(incoming)} 个文件）")
        limit = [] if args.all else ["-n", "15"]
        print(git("log", *limit, "--format=%h %s", f"{local}..{upstream}").stdout.rstrip())
        if not args.all and int(behind) > 15:
            print("仅显示最近 15 个提交，加 --all 查看完整清单。")
        if args.all:
            print(git("diff", "--stat", common, upstream).stdout.rstrip())
    conflicts = preview(local, upstream)
    shared = sorted(overlap.difference(conflicts))
    print(f"\n双方都改过的文件 {len(overlap)} 个，模拟合并冲突 {len(conflicts)} 个。")
    if conflicts:
        print("需人工处理的文件")
        for path in conflicts:
            print(f"  {path}")
    if shared:
        print("双方都改过且 Git 可自动合并的文件，建议回归测试")
        for path in shared:
            print(f"  {path}")
    if not int(behind):
        print("定制版已经包含对比端的所有提交。")
    elif not conflicts:
        print("未检测到文本冲突，合并后仍需编译并测试。")
    return int(bool(conflicts))


if __name__ == "__main__":
    # On Windows Git runs aliases through a pipe, which can default to the ANSI code page.
    sys.stdout.reconfigure(encoding="utf-8", line_buffering=True)
    sys.stderr.reconfigure(encoding="utf-8")
    try:
        sys.exit(main())
    except (RuntimeError, OSError, KeyError, ValueError) as error:
        print(f"检查失败  {error}", file=sys.stderr)
        sys.exit(2)
