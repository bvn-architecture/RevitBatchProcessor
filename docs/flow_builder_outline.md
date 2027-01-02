# Flow builder: outline

Written 27 December 2026. All three stages are built; see [the server README](../server/README.md). Flows run one step after another.

## Aim

Put a flow together on the web page from task blocks, check it, save it and run it, without
editing JSON.

## Recommendation: a vertical stack of blocks

| Layout | Good at | Weak at | Fits |
|---|---|---|---|
| **Stack of blocks** | Order is obvious; room for settings and warnings on each block; works in any window; simple to build | Branches would not show well | Flows which run one step after another, which is all the server does |
| Node canvas | Branching, merging and parallel paths | Much more to build; users arrange boxes by hand; poor on small screens | Worth it only once flows branch |
| Table | Comparing many steps and their settings | What feeds what is hard to see | A later "all flows" overview |

The data model does not tie this down: a node view could be added over the same saved flows.

```
 Blocks                 Flow: family library          Project: [ samples v ]
 ┌──────────────────┐   ┌───────────────────────────────────────────────┐
 │ search…          │   │ 1  Family report                    ▲ ▼  ✕   │
 │                  │   │    files: families · 4 instances      settings│
 │ Family report  + │   │    gives: reports                             │
 │ Save missing   + │   └──────────────────────┬────────────────────────┘
 │ Export NWC     + │                          │ reports
 │                  │   ┌──────────────────────┴────────────────────────┐
 └──────────────────┘   │ 2  Save missing families            ▲ ▼  ✕   │
                        │    files: hosts chosen by script      settings│
                        │    needs: the output of Family report         │
                        └───────────────────────────────────────────────┘
                        [ Check ]   [ Save ]   [ Run ]
```

## Behaviour

| Point | Suggestion |
|---|---|
| A block | A task from the library: name, one line on what it does, the files and values it needs, whose output it reads |
| Adding and ordering | Click or drag from the list; move with the arrows or by dragging |
| Links | Drawn from `needs_output_of`, not by hand. A step placed before the one it reads is marked |
| Check | For the chosen project: missing file sets and values, scripts not found, order. Without opening Revit |
| Preview | Which files each step would process, where that is known before running |
| Settings on a block | Instances, seconds between them, time limit, worksets. Saved with the flow; the task itself is unchanged |
| Run | As a chain: each step a run, stopping at a failure, steps can be switched off |
| Who | Looking is open as now; saving and running need the token |

## What it needs from the server

- Tasks gain `title`, `description` and `needs_output_of`.
- Flows made on the page are saved in a `flows` folder beside the projects, **not** in the script
  library: writing into its git checkout would get in the way of updating it. The library's
  chains stay, shown as read-only, with "copy to edit".
- A chain step can override the settings above.
- API: list blocks; read, check, save and delete a flow.

## Stages

1. Build, check, save and run flows from existing blocks.
2. Edit a project on the page: its file sets and values, so a missing one can be added where
   the check finds it.
3. Make a new block from a script (the script sent from a live session once it works).

## Not included

- Branches, conditions and loops: blocks run one after another.
- Editing script text on the page.

## To decide

| Question | Suggestion |
|---|---|
| Do flows need to branch or run two steps side by side? | Not at first. If they will, say so now, as it favours a node canvas |
| Does a flow belong to one project, or any? | Any; the project is picked when checking and running |
