# Freeboard user guide

Freeboard watches free space and starts a coding agent, with your prompt, when the disk gets full.

## Install

Download the file for your system from the [latest release](https://github.com/acierto/freeboard/releases/latest). `SHA256SUMS.txt` on the same page lets you check it.

- **macOS 11 or later:** open the `.dmg` (`arm64` for Apple silicon, `x64` for Intel) and drag Freeboard to Applications. It is signed and notarized, so it opens normally.
- **Windows 10 or 11:** run the `-setup.exe`. It needs no administrator rights. It is not code-signed yet: on "Windows protected your PC", click **More info**, then **Run anyway**. If the icon is hidden, click **^** on the taskbar.
- **Linux (Ubuntu 22.04 or newer, or similar):** `sudo apt install ./Freeboard-<version>-linux-x86_64.deb`, or make the AppImage executable and open it. In apt the package is `freeboard-disk`; Ubuntu's own `freeboard` is an unrelated program.

You also need a coding agent that is installed and logged in: Claude Code, Codex, Gemini CLI, OpenCode (for DeepSeek) or another command.

## Set up

1. Open Freeboard and go to **Autopilot**.
2. Choose your agent. If it shows **Not installed**, the page gives the install command, or takes the path to it.
3. Read the prompt and change what you like. **What the agent receives right now** shows it with the values filled in.
4. Set the two lines and what each should do.
5. Under **YOLO mode**, choose **Review and allow**. Until you do, no agent starts.

### What YOLO mode means

The agent runs commands and deletes files without asking, with your rights, anywhere you can write. Deleted files do not go to the Trash and Freeboard can't bring them back. Your prompt is the main safety rule, and Freeboard cannot check that the agent follows it. Keep backups of anything that matters.

The permission belongs to one agent and one exact command. If you change either, Freeboard asks again.

## The lines

| Setting | What happens when free space drops below the line |
| --- | --- |
| **Ask first** | A yellow or red dot on the icon and one notification. Nothing runs until you press **Run now**. |
| **Run right away** | The agent starts at once. |
| **Off** | Nothing. |

A line fires once, and again only after free space has climbed 1% of the disk above it. "Run right away" becomes a question, with the reason, when YOLO mode isn't allowed, the agent isn't found, the last run was inside the waiting time, or you chose mains power only and are on battery.

**Snooze** hides the question for an hour; reaching Critical interrupts it. **Not now** drops it until the line is crossed again.

## During a run

The icon shows a turning ring. **Watch** opens the live transcript. **Stop agent** ends the agent and everything it started. Freeboard also stops it at the time limit (20 minutes unless you change it), and when you quit.

"Freed" is measured: free space now, minus free space at the start. Other programs change it too. The bars per kind (Docker, Xcode and so on) are what the agent says it freed.

**Hide** only closes the window; open the run again with **Watch**, or on the **Runs** page. Finished runs stay there for 30 days.

An agent that asks a question ends its run. Open the run: its last message is shown under the transcript, with a box for your answer. Claude Code and Codex continue the same conversation as a new run, in YOLO mode. The other agents cannot do that from the command line. Runs from Freeboard 2.0.0 can be answered too, as long as the agent still has the conversation.

A run that fails, waits for a login or hits the time limit is never repeated automatically. The dot stays, with a note, if space is still low.

## The prompt

| Value | Becomes |
| --- | --- |
| `{free}` `{total}` | Free space and the size of the disk |
| `{target}` | The free space to end up with |
| `{low}` `{critical}` | Your lines |
| `{disk_snapshot}` | The biggest of a list of well-known folders, measured just before the run |
| `{protected}` | Paths the agent is told never to touch, with your own under **Folders to leave alone** |
| `{os}` | macOS, Windows or Linux |

Ask the agent to print lines like `FREED 4.2 GB docker` if you want the bars; the default prompt does.

## Where things are kept

Settings, the free-space history and runs are in `app.freeboard.desktop` in your system's application data folder. Transcripts are deleted after 30 days. Nothing is sent anywhere by Freeboard; the update check happens only when you click the version number. Your agent sends what it reads to its provider.

## Questions

**It says the agent is not installed, but it works in my terminal.** Click **Check again**. If that doesn't help, run `which claude` (or your agent) and enter the path.

**It says "Agent waited for input".** Nothing appeared for two minutes. Run the agent once in a terminal; it probably wants you to log in.

**Can I use another agent?** Yes: **Your command**, with `{prompt_file}` where the path to the prompt belongs. It must work without a terminal and without questions.

**Why is my free space lower than the agent claims?** Large deletions can take a while to show, and on macOS local Time Machine snapshots can hold the space for up to a day.

**Something looks wrong.** Please [open an issue](https://github.com/acierto/freeboard/issues). Read a transcript before sharing it: it can contain file names.
