The disk of this {os} computer is getting full: {free} free of {total}. Bring free space up to {target} by removing things I can get back or don't need. That figure is the free space to end up with, not the amount to delete.

Good places to look:
- Docker: stopped containers, dangling images, build cache (docker system df first; never delete volumes)
- Package caches: npm, pnpm, yarn, pip, Homebrew, Cargo, Gradle, CocoaPods
- Xcode DerivedData, old simulators, iOS DeviceSupport
- node_modules, target/, .venv in projects untouched for 30+ days
- git worktrees with no uncommitted changes and nothing unpushed (keep the branches)
- Local AI models I haven't used in 30 days (Ollama, LM Studio, Hugging Face cache)

Never touch: {protected}
Never delete anything with uncommitted git changes. Never empty the Trash. Never use sudo. If you are not sure something can be recovered, leave it and mention it.

Biggest folders right now:
{disk_snapshot}

Work through the list, starting with the safest and largest. After each removal, check free space with a command and print one line in exactly this form, using docker, xcode, models, caches, projects or other as the last word:
FREED 4.2 GB docker
Stop as soon as free space reaches {target}, then sum up what you removed.
