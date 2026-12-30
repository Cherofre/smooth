# 更新定制版 Smooth

日常开发使用 `cherofre/desktop-tweaks`。它跟踪个人仓库 `origin` 的同名分支。原作者仓库为 [fursonek/smooth](https://github.com/fursonek/smooth)，本地使用 `upstream/main` 查看最新代码。检查与合并均可直接引用它，无需先切换或推送 `main`。

## 日常检查

在定制分支的工作区运行以下命令。需要 Python 3.11 以上版本和支持 `git merge-tree --write-tree` 的 Git。

```powershell
git smooth-check
```

脚本获取 `upstream/main`，比较当前提交和上游的共同基点，列出新增提交、双方修改的文件及模拟合并冲突。它只更新远端跟踪引用和 Git 对象，不切换分支、不修改工作区或暂存区，也不会安装软件。未提交的改动不参与比较。显示的版本来自 Cargo.toml，同一版本也可能有新提交，以提交编号为准。

| 命令 | 用途 |
| --- | --- |
| `git smooth-check --all` | 查看全部新增提交和文件统计 |
| `git smooth-check --offline` | 不联网，使用上次获取的上游提交 |
| `git smooth-check --offline --target 0b93af7` | 只比较指定的本地提交 |
| `git smooth-check --offline --base 9969d92 --target 0b93af7` | 重放上次升级的预览，预期 23 个冲突文件 |

退出码 0 表示无合并冲突，1 表示发现冲突，2 表示检查失败。网络失败时脚本会报错。模拟合并不会应用本机的冲突解决记录，因此实际合并时需要手工解决的文件可能更少。

## 在独立目录合并

先检查版本和更新内容。若上游有尚未发布的提交，可用 `git ls-remote --tags --refs upstream` 核对发布标签，把下方的目标换成已获取的稳定版提交。以检查时选定的提交号命名临时分支，防止后续拉取改变本轮目标。

```powershell
$tip = git rev-parse --verify upstream/main
if ($LASTEXITCODE) { throw '上游引用不可用' }
$id = $tip.Substring(0, 10)
$branch = "integrate/$id"
$dir = "../Smooth-merge-$id"
git worktree add -b $branch $dir cherofre/desktop-tweaks
if ($LASTEXITCODE) { throw '未能建立临时工作区' }
git -C $dir merge --no-ff --no-commit $tip
```

在临时目录查看 `git status` 和 `git diff`。Git 会尝试复用相同冲突的历史解法，应用后仍需检查并逐个 `git add`。用 `git diff --cached` 复核结果。若要放弃正在进行的合并，在临时目录执行 `git merge --abort`。

在临时目录依次检查，任一步失败就先处理问题。建议额外试用桌面和全屏游戏的 Win 键、悬浮音乐控件、切歌与企业微信托盘提醒。

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked
cargo test --workspace --locked --release
cargo test --locked --release -p smooth-shell floating_player_hit_regions -- --ignored
cargo build --locked --release -p smooth-shell --bin smooth
```

确认无误后在临时目录执行 `git commit`，保留上游的合并历史。在原定制工作区确认分支正确且工作区干净，然后运行以下命令。若定制分支在此期间有新提交，快进会停止，此时需重新整合和测试。

```powershell
git merge --ff-only $branch
if ($LASTEXITCODE -eq 0) { git push origin cherofre/desktop-tweaks }
```

确认推送成功并取出需要的构建产物后，可在原工作区执行 `git worktree remove $dir` 和 `git branch -d $branch`。替换安装版前请备份原程序和数据。

## 新克隆的一次性配置

以下命令适用于刚克隆个人仓库、还没有 `upstream` 的情况。在本机已配置的仓库中无需重复执行。没有配置别名时也可以运行 `python scripts/check-upstream.py`。

```powershell
git switch cherofre/desktop-tweaks
git remote add -t main --no-tags upstream https://github.com/fursonek/smooth.git
git fetch upstream
git config --local rerere.enabled true
git config --local rerere.autoupdate false
git config --local alias.smooth-check '!python scripts/check-upstream.py'
```

`rerere` 记录保存在本地 Git 仓库，同一仓库的工作区可以共享，普通推送不会带走它们。新克隆需要重新积累记录。
