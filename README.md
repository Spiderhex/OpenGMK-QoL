
# OpenGMK - Extra

A fork of [OpenGMK](https://github.com/OpenGMK/OpenGMK) with quality-of-life features for making TASes.
Ultimately the goal would be to PR these into the  [main codebase](https://github.com/OpenGMK/OpenGMK).
Each addition has its own branch, and this branch has them all merged

### AI Disclaimer: All of these feature have been coded by Opus 5.6 (Claude).

The formats of savestates and `.gmtas` have been left untouched as to not break ongoing projects.

- [Rewind](#rewind)
- [Objects window](#objects-window)
- [Watch window](#watch-window)
- [Other additions](#others)

New windows can be opened from `Windows` → `Open`.

## Rewind

![The Rewind window](assets/qol/rewind.png)

Press <kbd>Backspace</kbd> to go back one frame without loading a savestate, or hold it to keep going back.
The key can be changed in the Keybindings window.

- The last 100 frames are kept in memory by default. This can be changed in the Rewind window, and 0 turns it off.
- Rewinding doesn't cut the recording. In read/write mode, later frames are only replaced once you advance again.
- Rewinding several frames in a row counts as a single re-record.

Like with savestates, files written by the game and the memory of DLLs aren't restored.

## Objects window

![The Objects window](assets/qol/objects-window.png)

Lists the objects in the current room and how many instances each of them has. Select an object to see its instances
with their IDs and positions, then click on one to open its instance report.
It can also list objects without instances, so you can see when one spawns and open its instance report

## Watch window

![The Watch window](assets/qol/watch-window.png)

Shows the values of the variables you choose. Values that changed since the last frame are highlighted in yellow.

- Type `object.variable` to watch every instance of an object, or `id.variable` for a single instance.
- You can also right-click a variable in an instance report to watch it.
- Watching an object keeps working when its instances are destroyed and created again.
- Good for tracking a player object values that get destroyed and restored when changing room

 The list is saved in `watches.txt` in the project folder.


## Others

- Can add or Remove amount of savestate slots as well as save/load them to/from a specified file
- Macros can now be split into multiple lines, and the textbox grows with the window. Spaces and line breaks are ignored.
- <kbd>Alt</kbd>+<kbd>Tab</kbd> out of the TAS Tool doesn't break pasting with <kbd>Ctrl</kbd>+<kbd>V</kbd> in the macro window
- The `(H)` and `(N)` modifiers now work in macros.
- The control window shows the elapsed in-game time below the frame count. It follows the room speed, so it stays correct if that changes during the game. good for game that pause the timer when pausing/transitioning from room to room, in cutscene, or that use gimmick change room speed.
