# ShadowCut guide

**English** · [Türkçe](guide.tr.md) · [Back to the README](../README.md)

The window can be closed at any time: recording and hotkeys belong to a small service,
whose icon stays next to the clock. "Quit" in the menu of that icon ends everything.

## The window

| Default hotkey | Action |
|---|---|
| Alt + F7 | Start or stop recording |
| Alt + F6 | Mark this moment of the running recording |
| Alt + F8 | Save the instant replay |
| Right Ctrl | Hold to talk |

The top line is the title bar and the menu in one: drag an empty place to move the
window, double-click it to fill the screen. On the right it shows on every page what
runs now. A click there saves the instant replay, or stops the recording.

The menu leads to three pages:

- **Record:** shows the newest clip with buttons to play, copy and edit it, starts
  recordings, turns instant replay on, marks the recorded sounds with a check and shows
  the clips before that one. "Change" leads to the settings behind a
  card, and a click on "System" switches the sound of all other apps on or off.
- **Clips:** shows the folders of the games at the top and the clips by day below,
  which can be filtered and searched. A click on a picture plays the
  clip, and the scissors open the editor.
  - A clip plays without sound on its card, for up to 30 seconds, while the mouse
    rests there.
  - A colored sign on every picture tells replays, recordings and cut clips apart. "Has a
    cut version" marks those from which something was cut. This is known
    on drives with NTFS.
  - "Cut" lists what you cut. Above it, "Delete the originals" moves the clips from which
    they were cut to the recycle bin, after a question with their number and size. What
    you cut stays, and so do favourites and clips with a draft.
  - The button next to the search sorts by date, size or name, also for the list in the
    editor.
  - The star marks a favourite, and "Favourites" shows only those. Clips keep their star
    when they are renamed or moved here.
  - While the folder of a game is open, buttons take the main color of its picture.
  - Drag a clip onto a folder to move it there, or onto the plus for a new folder.
    "Undo" brings it back. No other file is ever overwritten.
  - Drag a clip out of the window, such as to Explorer or a chat, to give away a
    copy.
  - Ctrl + click or the check mark selects several clips, Shift + click everything up to
    one, Ctrl + A all of them, and Escape none. They then move, copy and delete together.
  - Holding a clip and then pulling the mouse, or drawing a box from an empty place, also
    selects several. The bar above adds all of them to the editor, or moves, copies or
    deletes them.
  - Ctrl + Z or "Undo" brings deleted clips back to their folder, for the last 20
    deletions since the window was opened.
  - "Shrink" in the right-click menu writes a small copy of a clip (HEVC, at most 1080p and
    60 FPS). The clip itself stays.
  - Hold the row of folders and pull it left or right to scroll.
  - Folders are selected in the same way. Delete moves their clips to the recycle bin after
    a question. A folder that also has other files in it stays.
  - Right-click a clip, or click its three dots, to move it to a folder, copy its
    file, rename it, use its picture for the game, or delete its draft. For the clip
    that was clicked last, F2 renames, Ctrl + C copies and Delete asks before
    deleting.
  - Right-click a folder to pin it to the front, choose its picture, select it or delete
    it. Steam's own pictures are used if the game is installed there, and
    the icon of the game or app if its shortcut is found or it was seen running.
- **Settings:** a list on the left with video, sound, instant replay, hotkeys and
  everything else. Below "General", the live previews and the colors of the games can be
  switched off. In a narrow window it is a line of icons at the top. Drag the
  audio tracks by the dots to change their order in the file.
  - "Small files" in the video settings records HEVC with at most 15 Mbps.
  - "Limit for clips" tells you when they need more room than that. There is also a warning
    with less than 5 GB left on the drive. Nothing is deleted by itself.
  - If an app that you chose is open but cannot be heard in a clip, a message says so after
    saving.

Videos are saved in the `ShadowCut` folder of the Windows video library, unless
another folder is chosen. Every game has its own folder there, next to those that the
user created, with names such as
`Elden Ring\Elden Ring 2026-12-22 21.15.04 Replay.mp4`. What is recorded without a
game in full screen goes to `Desktop`.

Settings are in `%APPDATA%\ShadowCut\settings.json`, chosen pictures next to them
in `covers`, the pinned folders in `pinned-folders.json`, the
favourites in `favourites.json`, the look in `look.json`, the place of the window in `window.json` and where the icons of games are in `programs.json`. Unfinished edits are in `drafts`.

## Pictures of games

Games that are installed on Steam show the picture that Steam keeps on this computer. For
others, ShadowCut asks the shop of Steam once, and then that of Microsoft, which also has
games such as VALORANT. It keeps the picture in
`%LOCALAPPDATA%\ShadowCut\game-pictures`. Only the name of the game or its number there
is sent, never the name of a folder that you created. As with every connection, the shops see
your IP address. "Game pictures from the internet" in the general settings switches it off.
A picture that you chose always comes first.

## Messages above games

A small message in the upper right corner tells when a recording starts, when a recording
or replay is saved, and when a moment is marked. It never takes a click and is not part of
the video. It slides in and out, unless animations are switched off in Windows.
Games in exclusive full screen cover it. "Messages on the screen" in the
general settings switches it off; Windows' own notifications are then used instead.

## Watch a clip

A click on the picture of a clip plays it on a page of its own, without the editor.
The buttons at the top delete it, show it in its folder, copy its file or open the
editor. The volume only changes what you hear in ShadowCut, also in the editor, and
never a file. The bar with the time shows a small picture below the mouse, and the
button with the factor plays the clip slower or faster. The small orange signs above the bar
are the moments that were marked while recording. A click on one goes there.

Marks are kept inside the video file, so they stay with it when it is moved or renamed.
That needs a drive with NTFS. They are lost when the file is uploaded or sent.

"Cut out a part" puts two handles on that bar. "Cut and save" writes what is between
them to a new file, while the original stays as it is. Three choices decide how:

- **Lossless** copies the picture as it is, but may start up to one second earlier.
  **Exact** starts where you chose, and encodes the picture again if necessary.
- **FPS:** as they are, or at most 60 or 30.
- **Size:** as it is, or below 10, 25 or 50 MB, for places such as Discord. That lowers
  the quality and, if necessary, the resolution. Sizes that are too small for the length
  cannot be chosen.

Another FPS or size encodes the picture again, so it cannot be lossless. The first two
choices are remembered.

| Key | Action |
|---|---|
| Space | Play or pause |
| Left, Right | Five seconds back or forward |
| Page Up, Page Down | Play the previous or next clip |
| F, or a double-click | Full screen |
| I, O | Cut out a part that starts or ends here |
| E | Open the editor |
| Ctrl + C | Copy the file |
| Delete | Delete the clip, after a question |
| Escape | Leave full screen, or go back |

## Cut a clip

The scissors on a clip open the editor. The folders are on the left, with
the open clip marked and the size of every clip. While the mouse rests on a clip, a larger
preview plays next to it without sound. Click a clip there to open it, or drag it to another
folder or to the timeline, which adds it to the end. "Add to timeline" in the right-click
menu does the same. The buttons next to "Play" lead to the
previous and the next clip of the same list, and "Delete clip" moves the open one to the
recycle bin after a question. Every piece has its number, name and length above its
picture, in another color than its neighbors.

Above the list, "Clips" shows recordings and replays, and "Cut" what was cut from them.

Hold a clip in the list and pull up or down to select all clips on the way; the list scrolls
along at its edges. Ctrl + click adds a single one, Shift + click everything up to it, and
Escape lets go of them. Buttons below the list then add them to the timeline, or move, copy
or delete them, and dragging
one of them carries all. Delete does the same as the button while clips are marked.

Move the video right in the preview: the wheel brings it closer to where the mouse is,
dragging moves it, and a double click shows all of it again. This changes the whole
piece at the playhead, or a zoom while it is selected.

The gear at the top right shows the properties of what is selected, next to the preview.
They come in parts that open and close with a click on their name:

- **Position and size:** how large the picture is and what is visible of it, quarter
  turns, and mirroring.
- **Color:** ready-made colors, or your own brightness, contrast, saturation and warmth.
- **Zoom moment:** comes closer for a while: how close, where, when and how long. Its bar
  on the timeline can be dragged, and pulled at both ends.
- **Fade:** the picture comes out of the dark, or goes back at the end.
- **Sound:** the volume, and how long it takes to start and end softly.

Select several pieces to change all of them at once. The new clip looks like the preview.
Anything that changes the picture needs it to be encoded again, so it is not lossless.

Pull a slider or type a number. The arrow next to it returns to the usual value, and undo
works as everywhere. Where the window is too narrow for the panel, the two most important
sliders are above the timeline instead.

Pull the gap next to the folders or properties or above the timeline to make these parts larger or
smaller. The rows, small pictures and waveforms grow along, and ShadowCut remembers
the sizes. A double click on the gap brings the usual size back.

The timeline shows the picture and
every sound as pieces. The tools above it have their names below them; in a narrow
window only the icons are left, and the mouse shows the names:

- **Split** divides what is at the playhead. The two buttons next to it delete
  everything left or right of the playhead, up to the next cut.
- **Move:** drag a piece. Pictures always follow each other without gaps, so the
  others make room and a line shows where the piece will land.
- **Shorten and extend:** pull an edge. A piece can grow again up to the full
  length of its recording, so nothing is lost by cutting.
- **Select several pieces** with Ctrl + click, or draw a box, which starts in an
  empty place or anywhere with Shift.
- **Right-click** opens a menu with everything else: copy, paste, duplicate, mute,
  start or end softly, play again and again, keep only the selection.

Sounds follow their picture and light up with it. "Linked" separates them: then a sound can be
moved and shortened on its own. A selected sound can always be split, deleted and
made louder or quieter alone, and the two round handles at its top set how softly it
starts and ends. Sounds behind the end of the picture are dark and not exported.

Moments that were marked while recording have an orange sign above the timeline, which
follows its picture. A click on it goes there.

Edges snap to others nearby and to the playhead. "Magnet" switches that
off, and Alt does so for a moment. The slider on the right enlarges the timeline,
and "Fit" shows everything again.

The labels on the left change a whole sound: its volume, mute, and headphones to
hear it alone without changing the new file. Every sound has the color of its app,
taken from its icon if the app is not well known; drag it by the dots to change the
order, which is also the order of the tracks in the new file.

"Zoom in" shows the picture larger for three seconds from the playhead on. The
blue bar in the picture row is the zoom and moves with its piece: click it to change
it, drag its edges to make it longer or shorter, drag the picture to choose what is
shown, and turn the mouse wheel over the picture to come closer.
"Add clip" continues with another clip. The first one decides the size of the
picture; others get black edges if their shape is different. Sounds of the same
name become one track. The camera saves the current picture as a PNG file next to
the clips of the game.

"Add music" plays an MP3, WAV, M4A, FLAC, OGG, OPUS or WMA file from the playhead on;
dropping files onto the window does the same, and drops videos behind the clip. Music has
a line of its own and can be moved, split, faded and made quieter like every sound, but it
belongs to no picture: it stays where it is when parts of the video are deleted, and S, Q
and W only cut it while it is selected. The file itself is not copied. If it is moved or
deleted, the draft still opens and names what is missing.

Changes are kept as a draft on their own, so an edit can be continued another day.
Undo then leads back to the original clip. The draft ends with the export.

Above the timeline is the estimated size of the new file, which follows the edit.

"Export" writes a new file to the folder of the game at once; the original stays as it is.
You can edit another clip in the meantime: further exports wait in line, and the bar at the
bottom shows the progress and stops them. Until then, their clips cannot be deleted or moved.
Afterwards, buttons play the new clip, copy its file or show it in its folder.
"Options" next to it decides how, and is remembered in `export.json`:

- **Picture:** a fast copy without loss (the default), whose parts may start up to one
  second earlier, or exactly where you cut, encoded again if necessary. Zoomed clips, and
  pieces of different clips, are always encoded again.
- **Preset:** "Original" changes nothing, "Sharing" uses H.264 and "Small" HEVC, both with at
  most 1080p and 60 FPS. "Custom" is whatever you choose below.
- **Codec, bitrate and its mode:** as in the clip, or H.264 or HEVC with 2 to 60 Mbps,
  variable or constant. The estimated size is shown at the bottom.
- **File size:** as it is, or at most 10, 25 or 50 MB. All sounds are then in one track, and
  codec and bitrate are chosen for you.
- **Resolution and FPS:** as they are, or at most 1440p, 1080p, 720p or 480p with 120, 60 or 30
  pictures per second. The picture is then encoded again, and never enlarged.
- **Sound:** all in one track, for sharing, or each in its own, for further editing.

With "Only the sound" there, "Export" writes an MP3, M4A or lossless WAV file instead,
with everything together or with a file for each sound.

| Key | Action |
|---|---|
| Space | Play or pause |
| Page Up, Page Down | Open the previous or next clip |
| Shift + Delete | Delete the open clip, after a question |
| S | Split at the playhead |
| Q, W | Delete left or right of the playhead |
| Delete | Delete the selected pieces |
| Ctrl + C, X, V, D | Copy, cut, paste, duplicate |
| Ctrl + click, Shift + drag, Ctrl + A | Select several pieces, with a box, or all |
| K, N | Switch the link of the sounds or the magnet |
| Alt + drag | Move without snapping to edges |
| L | Play the selection again and again |
| Z | Zoom in at the playhead |
| P | Save the current picture |
| I, O | Start or end the clip here |
| Left, Right | One picture back or forward, one second with Shift |
| Up, Down | Go to the piece before or after |
| Home, End | Go to the start or the end |
| Ctrl + Z, Ctrl + Y | Undo, redo |
| Ctrl + mouse wheel | Zoom the timeline; with Shift the wheel scrolls it |
| Shift + Z | Show the whole timeline |
