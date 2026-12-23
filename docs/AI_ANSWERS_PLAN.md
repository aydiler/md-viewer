# Plan: checking an AI's answers in md-viewer

**Status:** Idea, nothing built (2026-12-23). Builds on comments (devlog 245), the
direct line to Claude Code (devlog 247, a trial) and the change review (devlog 244).

## The problem

People who let an AI agent lead the work spend much of their effort checking it.
Claims are often stated more strongly than they were checked, answers are long, and
several sessions run at once. Most of this happens in the agent's answers in the
terminal, which md-viewer never sees: it only sees files.

No AI runs inside md-viewer. The aim is not a more accurate agent but a cheaper check.

## Ideas, in order

1. **Open the agent's last answer.** Select a sentence, choose *Check this*, *Explain
   simply* or *Already tried?*, and send all remarks at once. Comments and the direct
   line exist. New: getting the answer in, and the ready-made requests.
2. **"Waiting for you".** One page across sessions: open decisions, what runs, what is done.
3. **A log of what was tried** per project: idea, result, why it failed, link to the
   evidence. Search in Folder already finds things in it.
4. **Showing claims without evidence**, from labels the agent writes. Last, because
   agents asked for such labels hardly used them where they counted.

## Trial before building the first idea

A command outside md-viewer writes the last answer to a Markdown file and opens it in
the installed md-viewer; comments go back with *Copy for AI*. Use it for a week.

- Continue if it is still used at the end of the week and several remarks go back at once.
- Stop if quoting in the terminal stays the habit.

## Others

[Plannotator](https://github.com/backnotprop/plannotator) (Apache-2.0, runs in the
browser) annotates plans, files and the agent's last message, and has an inbox for
several agents (its README, read 2026-12-23). Ideas 1 and 2 are not new. md-viewer would
add a native window, editing, the change review and AI Memory.
