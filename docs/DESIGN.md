# How Smooth Desktop works

This is the map: what the parts are, which rules hold them together, and the reasons that cannot be read from the code.

## Rules

1. **The taskbar can always be brought back.** Everything that touches it is written so that the program may die on the next line.
2. **Nothing runs when nothing happens.** The program sleeps in `GetMessageW`. There are no frames, no polling for things that can
   announce themselves, and what must be polled (processor load, for example) is polled only while it is on screen.
3. **What moves is moved by the compositor.** The program says where things should end up; Windows' own compositor gets them
   there, on its own thread and at the refresh rate of each screen. A busy program does not make a movement stutter.
4. **What can be decided without Windows is decided in `core`** and has tests.
5. **No guest code in other programs.** No injection, no hooks inside other processes, no changed system files.

## Crates

```
motion   springs; no dependencies            ┐
shapes   colours, palettes, rectangles       ├ MIT or Apache-2.0, usable on their own
compose  glass, text, small moving parts     ┘
core     settings, dates, search, parsers, which button belongs to which window
platform windows, keys, sound, media, network, notifications, taskbar, tray
shell    state, views, input, and the loop that ties them together
```

`compose` knows nothing about the shell, `platform` draws nothing, and `core` has no Windows in it.

## One screen

Each monitor has a pair of windows covering all of it:

- the **showing** window has no redirection bitmap, holds the tree of visuals and lets every click through;
- the **input** window is invisible and has a region cut to the islands and panels, so clicks elsewhere reach whatever is below.

One pair per screen, however many islands there are, is what makes an island able to grow into a panel, or to send one out, without any
window being resized. The quick settings and the preview of a screenshot take the place of their island (`grows_from` in `shell/overlay.rs`). Everything
else that belongs to the bar comes out of it and leaves it as it is (`drips_from`), so the button that opened a panel is under the pointer to close it again. With
*Floating quick settings* these do so too.
Neither window ever takes part in Alt+Tab or “show desktop”. They are not marked as left out of the live preview of Windows (`DWMWA_EXCLUDED_FROM_PEEK`), although
that would keep them in sight during Win+,: with the mark they are missing in the pictures that slide by when a swipe on the touchpad changes the desktop.

Above the painted content come live window pictures from the window manager (`compose/thumbs.rs`).

## Glass

A `Glass` is a backdrop, a tint, a rim, a shadow and content. All of them are tied by expressions to **five numbers in one property
set**: x, y, width, height, corner radius. The springs run on those numbers. The parts cannot drift apart while the shape
changes, because none of them has a size of its own.

Three backdrops: *live* (blurred windows behind, from the host backdrop brush), *wallpaper* (a blurred picture painted once, the
cheapest that still looks like glass) and *solid* (also used when Windows is told to show no transparency).

The live backdrop shows what is behind the *window*, never the glass below in the same window. So a menu, which opens over panels, has a second
blur between backdrop and tint that takes care of those (`Glass::over`).

There is one kind of glass. Whatever opens has the tint, the rim and the shadow of the bar, so all of it follows the slider in the settings. A look of its own for
the quick search was tried: next to the bar it seemed to be from another program.

## Movement

`motion` describes springs by angular frequency and damping, and keeps an exact model of each one that runs. When a movement is
interrupted, the model supplies the position and the velocity at that moment and the next spring starts from there. This avoids asking
the compositor, whose answer would be a frame old.

Measured, because the documentation says otherwise: what the Windows spring animation calls `Period` is `1/ω`, not the time of one
oscillation.

Three things move on layers of their own, so that they never have to know about each other:

- An island sits in a *carrier* (`compose/play.rs`) that takes it over the edge of the screen and back. All islands set out from the pointer: the delay grows
  with the distance to it, and what is close starts smaller and is damped less, so it swings further. That is why the bar looks fullest where the
  pointer is. A carrier that is called back halfway turns around where it is.
- An app icon is two visuals. The outer one glides along the bar and grows under the pointer, by an expression; the inner one is squashed by a click
  and hops.
- The highlight of a button is squeezed, and a round light clipped to the button spreads from the click. It is thrown away afterwards.

To put a moving value somewhere *at once*, start an animation of a millisecond (`glass::put`). Stopping the old one and setting the value looks right
and is wrong now and then: the compositor skips a value it believes to be there already, and does not know where an animation has left it.
For the same reason a spring from a value to the same value is not started at all.

If Windows is set to show no animations, values jump and only short fades remain.

## Painting

A view is a function `fn(&mut Ui)`. It draws itself and, in the same pass, records what it is made of: clickable spots with their action and
accessible name, and things that must move (progress, wave, caret, running text). The record is then used for hit
testing, keyboard focus, hover frames and screen readers. There is no tree of widgets that could disagree with the picture.

Everything that changes has a topic (a bit). A message sets bits, and a surface repaints if it cares about one of them. Long lists are
painted in strips, only near what is visible.

Direct2D draws into composition surfaces. The device is WARP, Windows' software rasteriser: the pictures are small and
rarely change, and on the computer this was written on the driver of a hardware device alone took the program from 31 to 110 MB. The blur, the springs and the blending are done by
the compositor on the graphics card either way. The device can be lost at any time, so everything on it can be rebuilt.

Icons are taken straight from the files they are in. The usual way, `IShellItemImageFactory`, leaves every icon it has touched in a list of the shell's, at
256×256 and for as long as the process lives, which made 48 MB for some 230 apps.

## The loop

```
wait → window procedures write events into a queue → events and messages from
threads change the state and set topics → repaint what cares → publish names
for screen readers → wait
```

A window procedure only writes down what happened. Nothing re-enters the program halfway through a change, which is what makes one
mutable `App` possible without locks.

Four things learned the hard way:

- wait in `GetMessageW` with a timer, not in `MsgWaitForMultipleObjects`: the compositor sends out changes from inside `GetMessageW`;
- `GetMessageW` handles *sent* messages without returning, so an event written down there is followed by a posted one;
- the dispatcher queue controller must live as long as its thread;
- do not touch the compositor in a tick that changes nothing, because every touch makes it draw a frame.

Slow work (files, network, icons, sound, media) lives on other threads and answers with messages.

## Keys

The low-level keyboard hook has a thread to itself and only runs a small state machine (`platform/keys.rs`, tested key by key). If the hook did
not return within the time Windows allows, it would be removed without notice, so nothing else may happen there. The machine also compares
its idea of the held keys with the real one, since key releases disappear behind the lock screen and administrator prompts. And a release always
goes where its press went: if Windows saw Ctrl go down and not come up, it would stay down for every program.

## Handing on the keyboard

Start needs the keyboard, so its window is the one in front when something is launched from it. Windows lets a program we start take over from there,
but takes that right back at the next key, and the release of Enter is one. A browser that is running already never had it. The new window would then
lie on top without the keyboard. So whoever starts something says so (`App::expect`), and the first window that is new, or that flashes because it may
not come forward, is brought to the front by us. If the keyboard has moved on in the meantime, nothing happens. If no window comes, the keyboard
goes back to where it was before Start.

## What was copied

`core/stash.rs` keeps the list, `shell/clips.rs` does everything with it. Pictures are saved the way they were copied, each in a folder
of its own, so that the file can have a name that says something wherever it is dragged to. The folder is named after the
picture, so the same one is never there twice. There is room for 60 pictures and 150 other things unless the user wants more or less; what is kept
for good does not count. How a text looked (`HTML Format`) lies in a file beside them, as it may be a hundred times longer than its words, and goes when
the text does. It is read again only to be pasted.

Deleting asks in the place that was clicked (`State::sure`), and only for the item that is selected: pointing at another one is a no. What is deleted leaves the list and the
file at once, but stays in memory with its files on the disk for ten seconds (`Stash::throw`, `undo`, `forget`). Copied again in that time, it is the same item as before.

What was copied is told in an island at the end of the row (`Told`). It takes the room that is left there and moves nothing; without room it is not shown,
and the pill does not step in for what was copied in another program.

Retouching (`shell/touch.rs`, `views/retouch.rs`) takes the place of the list and has its size. `shapes/sketch.rs` knows what was done: which part of the
picture is seen, how it is turned, and the lines in pixels of the *original*, so they stay where they belong whatever comes after. `compose/easel.rs` paints
the picture once for every step. The line under the pencil is a layer of its own and the frame of a cut is moved, so the picture is never painted while the
hand moves; turning, mirroring and cutting are movements of the compositor. The finished picture is made from the file on a thread, in full size. It is
always a new item. A text is laid out by paragraph (`compose/written.rs`), and only a paragraph that changed is laid out again.

Pasting is a short wait rather than an action. The thing goes on the clipboard, the window from before gets the keyboard back, and Ctrl+V is only
pressed once that window has had it for a moment and *every key is up*. An Enter still held down would repeat in the other window, and in a chat that
sends the message. If the window does not come, or runs as administrator, it stays with copying, and the pill says so.

A picture counts as a screenshot if it comes from a program that takes them, or right after the keys for one. It then flies from
the pointer to its place in the island at the end of the bar. While the editor of the Snipping Tool is in front, each stroke copies the picture again;
only the last version is worth keeping, so it replaces the one before.

Windows runs a drag in a loop of its own until the button is let go. That loop has a thread for itself (`shell/take.rs`), which borrows the state of the
mouse from ours, or the bar would stand still for as long. Only copying is offered, so no program can take the file out of the list.
The picture on the pointer is ours: Windows draws one only over programs that ask for it, and none on the way there. It leans back from the way it
goes, and a screenshot that nobody took flies back to its place.

## Taskbar

1. `hide` writes the current state of the taskbar to `taskbar.txt`, then sets it to hide itself and hides its windows. While the file
   exists there is something to put back.
2. The guard process waits for the main one to end, for whatever reason, and puts it back. It is started by an intermediate process that ends at once,
   so it does not belong to the process tree of the main one and “End process tree” does not reach it.
   If Explorer is down at that moment, the guard keeps trying for ten minutes.
3. If both die, the next start (or `smooth-desktop --restore`) finds the file.
4. If Explorer restarts, it broadcasts `TaskbarCreated`. The new taskbar is hidden again.
5. Explorer shows its taskbar for a moment whenever a screenshot begins or ends. So it is fully transparent as well (`veil`), and nobody sees it before it
   is hidden again. A property on the window says that this was us; it is visible again before anything else is put back.

Whoever asks Explorer for something waits for its answer. That is what the thread `taskbar` is for: the interface only ever leaves a
request there and goes on, even if Explorer never answers. On the way out it waits two seconds, and leaves the rest to the guard.

The bar reserves its strip as an ordinary app bar, so maximised windows end above it. A bar that hides by itself reserves nothing.
A second copy of the program (`--strip`, gone at once) says where the strip is: Windows hands the rectangle over in shared memory, but only
between two processes, and the first `Shell_TrayWnd` it finds is our own.

## Hiding

What a screen shows of the bar is one of four things (`Side` in `shell/overlay.rs`): all of it, only the pill or a screenshot, only a panel in the middle
of the screen, or nothing. A pure function decides, from whether the bar is unwanted there (a full-screen window, the setting, a window that
reaches it), whether the pointer called it back, whether something of it is open, and whether the pill has something to say.

- The pill keeps a player that was paused for five seconds and then goes back to its greeting (`State::played`): browsers offer a player for as long as a tab
  is open. One timer, set to that moment, ends it. The home panel still has the player.
- The signs beside the clock are one button for the left hand and several for the right one (`Spot::parts`): each has the lines the taskbar of Windows has for it, with the
  same addresses (`Menu::Sign`). These were read from `SystemTray.dll`, and the words from its resources.
- The islands are one row in the middle of the screen. A pill that comes out alone takes the middle itself, and slides to its place in the row
  if the rest of the bar follows.
- With nothing to show, the window is hidden too, so the system can hand the screen to a video or a game directly.
- The input window keeps a thread of two pixels along the edge. Touching it lights up the place at once, and 30 ms later the bar comes out
  from there. It leaves once the pointer is 80 units away.
- What is full screen has the edge to itself, without the thread. A video has buttons down there, and in many games the pointer wanders about
  unseen while the mouse turns the view.
- The space between an island and the edge belongs to the island. The pointer that called the bar is right there, so it already points at something,
  and the edge is easy to hit.
- To notice windows that come close, Smooth listens to the end of every move, and to changes of place only from the thread of the window in
  front: listened to globally, they are reported for everything that moves, the pointer included. A look every two seconds catches the rest.

## Panels out of the bar

- The home panel, the clipboard and the Drop Zone come out of the pill, Start out of its button, and all of them end at the same height over the bar. It is the drop of the
  quick search with other springs (`Motion::pour`): the bead sets out alone and opens up to all sides 65 ms later, or it would shoot up as a column.
- Start is two pieces of glass: the panel, and the line of the quick search over it (`Slot::Seek`). The line is a drop out of the far end of the panel. Its near edge has
  the spring of the panel's height (`Drip::riding`), so it goes up with that and comes off at the end of the way, without a timer. With the bar at the top it is the
  other way round: the line comes out of the bar, and the panel out of the line.
- The line is the one of the quick search and what is found is drawn by the same function (`find::found`). Its key goes to that line while Start is open. There is one
  search, in two places.
- Start has one size, whatever was used lately and whatever is found. The pinned apps lie next to the bar, where the pointer is.
- Panels out of the same island turn into one another. While one hangs over the pill, that keeps its usual height: a notification is in the list of the panel, and
  nothing has to move for it.

## Another desktop

While the desktops change, Windows shows them sliding by in a window of its own (`VirtualDesktopHotkeySwitcher`). It lies in a layer above everything that is always in
front, and no ordinary program can put a window over it. So the bar was gone for as long as it took. With Win+Ctrl+← and → Smooth Desktop does it alone:

- `platform/desks.rs` asks Explorer for the next desktop and goes there at once, without its pictures. These interfaces are not documented. If Explorer does not know
  exactly these, there are no `Desks`, the keys stay with Windows, and the switch is not in the settings.
- `compose/slide.rs` lays a page for each desktop next to the other, in a window right below everything that is always in front, one on each screen. A page
  is the wallpaper and a live picture of the windows on that desktop, drawn and moved by the window manager. Then the window goes, and the real desktop is there.
- It moves on a spring (`Motion::travel`), which the window manager gets as pieces of a curve. Pressed again on the way, it goes on from where it is and as fast as
  it is. Without animations there are no pictures.
- `shell/desks.rs` has a thread for it, since Explorer may take its time. It sleeps between the keys, and there are no windows or pictures then. From the key to the
  first movement it takes about 50 ms.
- Ours leaves the keyboard with nobody, or with a window that is gone, so `settle` hands it to the one in front.

A swipe on the touchpad gets there too (`platform/swipe.rs`). The settings of Windows can let it press keys (“Custom shortcut”), and Smooth Desktop chooses
Win+Ctrl+← and → for the fingers that go to other desktops, and only for these. Explorer sends them once the fingers have moved a little, so nobody has to listen to the
touchpad, and if we are gone the keys mean the same to Windows. What was set before stands next to each value and comes back at the end. Explorer keeps these settings
in memory: it is told about each change the way the settings of Windows do it, and nothing is changed if it does not know them by the numbers we expect.

Without all this it is Windows that slides the desktops. There the bar is part of both pictures and moves along with them.

## Quick search

It comes out of the pill as a drop (`compose/drip.rs`), and nothing of it exists before its key is pressed: no window, no list, no timer.

- A bead starts behind the pill, pushes through its edge and spreads out. The bridge between the two is drawn once for each of 34 widths of the gap when the search
  opens. Which drawing shows is an expression of the two shapes in the compositor, so the bridge can neither lag nor come at the wrong moment, and our
  thread sleeps meanwhile. Opened again while it is on its way back, it turns round where it is.
- A bar that is hidden sends out the pill alone, and the drop comes with it.
- The field stands next to the pill and the best answer next to the field, so with the bar at the bottom the list grows upwards (`Out::from_end`, which the chrome has to
  say too, or the list is seen scrolling there). The keys follow that: up goes on to the next answer. The mark on the chosen line is one shape, which the compositor slides from line to line.
- It has two sizes, the line and the whole list. The height does not follow the number of answers, which is another one with every letter.
- New letters take the list back to the best answer (`App::rewind`). Files that are found later do not: a list turned by hand stays where it is until the next
  letter or arrow key (`App::browsed`), and an answer that changes nothing to be seen draws nothing.
- Its edges can be pulled (`find::pull`). It stays over the middle of the pill, so both sides move at once. The size is kept as a width and a number of lines, and a
  screen too small for it shows less without forgetting it.

Its keys can be chosen (`core/chord.rs` says which may be). While the settings wait for them, the hook hands them the next key instead of doing anything with it
(`Key::Record`), so also Win, Alt+Space or keys of other programs can be pressed there. It does so for one key, and only while one of our windows is in front: a shell that
hangs costs one key and not the keyboard. Keys with AltGr never count, as that is how signs are written. The keys of the colour picker (`Shortcut::Pick`) are
chosen the same way, and the two can never be the same.

Start and the quick search ask `shell/search.rs` and draw the same lines (`views/results.rs`).

- Everything but files is answered at once from what is in memory. The index of Windows is asked 40 ms after the last key, and only if the usual folders had
  fewer than eight answers. Until it has answered, files that still fit what was typed stay, or the list would jump.
- `core/habits.rs` counts what is chosen, at most 500 things, in `search.json`. What was chosen often and lately comes up. Files are left out when recent files
  are switched off.
- `platform/vscode.rs` reads what VS Code opened lately from its own database, without writing or locking it, when Start or the search opens and on another thread. The language
  of a project comes from the files next to each other in its folder (`core/projects.rs`). Both are kept until one of them changes: 30 ms the first time, 1 ms after that.
- The menu of the explorer, its properties and “open with” load what other programs have added to Windows. So they run in a short-lived process of ours
  (`--on-file menu x y path`), which ends 15 seconds after its last window. If something in there crashes, the bar does not notice.

## Lyrics

`core/lyrics.rs` reads the timed lines and says which one is sung at a moment, and when to look again. `core/song.rs` makes the questions to LRCLIB out
of what a player says, which in a browser may be the title of a video, and picks an answer only if it is sure: no words are better than wrong ones.

They must cost next to nothing, because music plays for hours:

- One timer, set to the moment the line changes, so the program wakes once per line. There is none while the music is paused, the screen is off or nothing shows the lines.
- A new line is not a refresh. `Overlay::sing` hands the words to the part that shows them (`compose/parts.rs`, `Verse`): two small pictures are painted, and the
  compositor slides them. Nothing is laid out again. That takes about half a millisecond.
- The pill has one width for all lines, taken from the settings, so the islands beside it never move because of a word.
- Each line has two faces. The next line in small and the sung line in large take the same way, equally wide and high at every moment, while the light goes
  over from one to the other: that looks like one line that grows. When lines follow quickly the way takes less time.
- The island of their own rests on the picture of the wallpaper alone. Glass that blurs what is behind it would be worked out again
  whenever a window moves under it.
- All the words beside the home panel (`Slot::Beside`) are a list that is painted once. The sung line lies over its dim copy as a small bright picture, which fades
  in while the compositor moves the list to bring it to the middle. After the wheel the list rests for five seconds. It exists only while the home panel
  or the Drop Zone is open. These two are equally large, so from one to the other it is the same surface in the same place, and nothing is made anew.
- `bar.lyrics_off` is the button in the player. It takes away the line and all the words together, and nothing is looked up any more. `bar.lyrics` and `home.lyrics`
  stay as they were chosen, so the same button brings back the same picture, from memory if the song is still the same.
- Each player has a card, and the next ones look out below the one in front (`compose/deck.rs`). `platform/media.rs` listens to all of them, but only the one in
  front tells where it is in its song. When another one is asked for, the cards change places at once and `Playing::turn` tells the answer from what was sent before
  it. The one in front goes up and the other one down until they are clear of each other. That is when their order changes, so nobody sees one pass through the other.
  A third card gets in between only while the one that goes is hidden. The cards behind have no words and no picture, and nothing in them moves.
- The ground of the player (`shell/cover.rs`) is its cover at 40 × 40, blurred, and never brighter than white words allow. It is made once for each cover.
  The compositor shows it twice, large, and turns both slowly against each other while the song plays (`compose/stage.rs`), so the colours drift and nothing is
  painted for it. It stands still when the song does, and is gone with the panel. The next song fades in over this one.
- `home.lyrics` is not written until somebody uses the switch. Until then it follows the bar, so nobody's songs are looked up without having asked for it.
- Songs are looked up on a thread of low priority, half a second after the song has settled, so skipping through a list asks for nothing. Answers, also
  the empty ones, are kept in memory and never written to the disk.

## Louder than 100 %

Windows turns apps down, but not up. For an app that is to be louder, `platform/boost.rs` turns it down by 60 dB, takes what it plays (process loopback, part of
Windows 11), makes it louder in `core/boost.rs` and plays it again on the same output. There is nothing to install and no driver.

- It is off until somebody wants it (`sound.beyond`). Switched off, every app is as loud as by itself, and what was chosen for each is kept for the next time.
- It takes one thread for each app that is louder, and about 0.3 % of one processor core. Three seconds after the app went silent the thread
  stops taking sound and sleeps. With no such app there is no thread at all.
- Peaks that would be cut off are turned down from 2.5 ms before they come. The two clocks drift apart; now and then a single frame more or less makes up for it.
- The app is turned down by the volumes of its channels. The volume everybody sees, and which some apps set themselves, stays as it is and goes on working.
- What is brought up by a thousand must have been turned down, or a whisper would become a scream. Loud sounds give themselves away, quiet ones do not. So whatever
  may bring an app up again (another program, a new sound session, another output) silences its stream at once, about 30 ms before it could be heard. It takes a look and
  60 ms to go on.
- `FLOOR` is our mark as well: channels at exactly that were turned down by us. So a copy that comes after a crash, the guard and `--restore` can put everything right
  without a note of what there was. Windows keeps the volumes of an app that ends for its next start, so our mark is taken out there too (`sweep`).
- Going beyond 100 % and coming back is heard as a gap of a tenth of a second, once. While the slider is dragged about, the stream stays.

## Headphones

`core/headset.rs` tells from the list of outputs who came and who went. A pair that is gone for less than two seconds, as when it changes from music to a call, was never away.
The card (`compose/headset.rs`) is painted once, in two or three pieces, and the compositor brings them together and fills the ring. Windows learns of the battery a moment
after the sound, so it is asked at once, after 1.2 seconds and once more. Nothing is asked while no headphones come.

## Drop zone

`shell/zone.rs` does the work and `views/zone.rs` draws it. At rest there is nothing of it but `links.json`: no thread, no timer, no open port.

- The places open softly while something is dragged over the pill, which they cover. So the stash is next to the bar, where the pointer already is, and the other two count only after
  0.4 seconds: nobody sends a file to a server by letting go too early.
- What is dragged hangs on the pointer as a card of ours (`shell/guest.rs`, `views/guest.rs`). Windows has a picture of its own for that, but it lies below our windows, which stay on
  top, so for what we have a place for it is not asked to show it. The names are read when the pointer comes in (`shell/drop.rs`), the sizes on a thread, because the files may be far
  away. The card is painted once, and again when its picture or its size arrives; `play::Held` moves it, as it does with what leaves the stash.
- The light below the pointer (`compose/light.rs`) is three round gradients for each place: a wide one, a small bright one ahead of it, and one that only the edge shows. All of them hang on
  four numbers with springs, so the compositor moves them and no page is painted while the pointer moves, not even when another place is chosen. Each place cuts off what
  falls beside it, and those that are not chosen show less than a third. It exists only while the places are open, or while something is dragged over an open page.
- Everything about it has one size, that of the home panel (`views/zone.rs`, `size`): the places, every page, and the way back. The height is taken when it opens and stays until it
  closes (`level_zone`), so nothing moves when music starts in the meantime.
- What it is doing stands in an island of its own beside the pill (`Island::Zone`, `Zone::bubble`), which exists only for that long: how far an upload is and how fast, how it ended, or the
  phone. The pill goes on with the lyrics. The island is as wide for 1 % as for 100 %, and it moves only what is on its side of the pill (`side_by_side` in `shell/layout.rs`), so the pill
  and an open panel stay where they are. While the bar is hidden, the pill comes out to say how an upload ended.
- Links speak the protocol of Send. `core/send.rs` has the format, `platform/crypt.rs` lets Windows do the cryptography (HKDF, AES-128-GCM), `platform/send.rs` sends 64 KB at a time over a
  WebSocket. A gigabyte never lies in memory. Several files or a folder are packed first (`files/pack.rs`), into a file that goes with the upload.
- One upload runs at a time. While the network is away it tries again after 2 seconds, then 4, and so on up to a minute; a server in trouble is asked four times.
- `platform/share.rs` is a small web server for the talk, written on plain sockets. It listens on the address of the local network alone, never on all of them, and only between "Start" and
  "Stop"; it closes by itself after ten minutes without a phone, or when the computer leaves the network. Pages wait for news in a request that is answered as soon as there is any (or after 20
  seconds), so nobody has to ask again and again.
- The address holds ten random letters. Whoever types it uses four digits instead: ten wrong ones shut the door for a minute.
- The page of the phone (`core/share.html`) is one file without anything from elsewhere. It is not encrypted on the way: a certificate that a phone would accept cannot be had for an
  address like 192.168.1.20.
- A file from the phone lies hidden in Downloads until it may stay, and then only changes its name. Pictures are shown at once from a folder of ours, which is emptied with the next
  talk. Windows marks what stays as coming from elsewhere.
- `core/qr.rs` makes the code. It is painted in whole pixels, black on white in both themes, or cameras would have a hard time.

## Settings

One page is about one thing and has everything that belongs to it (`views/settings.rs`). A function, its switch and its keys are one row: keys on a button can be
chosen, those on a plain cap belong to Windows. Rows that go together lie on one card. For that a page is laid out twice, first without painting, to
know how high its cards are. Things that are only there or not are tiles with a tick. A row that would do nothing at the moment is left out, and what two rows would ask is asked in one:
whether notifications show in the pill, and for how long.

## Quick settings

`Config::quick` holds two lists, the large and the small tiles, and the order of the four parts of the panel (`Block`). What is in neither is offered on the page “Customise”, unless this computer cannot do it.
`views/tiles.rs` knows for each tile how it looks and what it does, so the panel and that page draw the same thing.

- A dragged tile takes its new place while it is still held, and the others make room. Each is a sprite with a name, so the compositor slides them.
  The page keeps its size as long as the button is down, or the place under the pointer would run away from it.
- A part is dragged by its name. Where it goes depends only on the heights of the others (`moved`), not on where it is now, so held still it never jumps to and fro.
- The volumes of the apps open right below the volume, in any order of the parts. The small tiles leave meanwhile, so the panel keeps its size.
- Nothing here is watched. `platform/switches.rs` looks when the panel opens, and at the hotspot every four seconds while its tile is in sight, because devices come and go.
- Windows has a public interface for the hotspot and the screens. Night light and nearby sharing have none. They are set through the
  libraries behind its own settings, which the registry names. Those are loaded in a short-lived process of ours (`--switch night on`): should they ever
  crash or hang, the bar does not notice. How they stand is read from the registry.
- If Windows refuses, or a later version works differently, the page of its settings opens instead; for the
  hotspot and the screens the pill says so. The tile then shows what is true and not what was asked for.

## Moving windows

A preview dragged out of the bar becomes a card of its own (`Overlay::haul`). It follows the pointer without a spring, on every
screen it touches, so between two screens each shows its part. The outline is where the window will go; no outline means that
letting go changes nothing: over the bar, over the place the preview came from, or on the same screen for a maximised window.

`wins::landing` works that out from the window as it is now, and `wins::move_to` does it. An ordinary window keeps its size,
corrected for the scale of the other screen, and its invisible edges do not count. A maximised one has to be restored first:
Windows keeps it on its screen otherwise. Everything is posted, never sent, so a program that hangs cannot take the bar with it.

The live picture is moved, not registered again, or it would blink with every step of the mouse.

## Notification-area icons

Programs send their icons to the window of class `Shell_TrayWnd`. Smooth has one of the same name in front of Explorer's, reads each request, and
passes it on unchanged, so Explorer stays up to date and takes over without a gap when Smooth ends. The layout of those requests is
not documented by Microsoft; the notes of the [ManagedShell](https://github.com/cairoshell/ManagedShell) project (Apache-2.0) were the source.
The parser accepts any bytes without panicking.

## Agents and faces

The agents of T3 Code come from its database, `userdata/statev2.sqlite`. It is opened read-only and only for the length of one query (3 ms on a
database of 1.2 GB), because T3 Code replaces the file when it tidies up, and only after its write-ahead log has changed. The query asks for
titles and states, never for messages. `core/agents.rs` decides what they mean, by the rules T3 Code applies itself. A database this does not
understand is the same as none.

Windows gives other programs the words of a notification but not its picture. That is in the original text, which Windows keeps in
`wpndatabase.db`; it is opened read-only, with the SQLite that comes with Windows, and only when there is a new notification. If that ever stops working, the icon of the app
is shown instead.

The same text can say where a click leads. An address that anybody can open is opened; what only the sender understands is not guessed at, and the app
comes forward instead. A message never puts a window away, as a click on the icon does.

## Uninstalling

Windows has a list of apps and a list of uninstallers, and nothing that ties one to the other. `core/removal.rs` does, by the name without its
version, the program the entry shows as its icon, and the folder. A folder that holds several entries proves nothing, and two entries that fit equally
well are none. Then, and for everything without an entry, the menu leads to *Installed apps* in the settings of Windows.

Packages are removed by Windows directly, games by Steam, and the rest by their own uninstaller. Quite a few of those ask nothing, so Smooth does, and
names what the entry says: “Git”, not the “Git Bash” that was clicked. As uninstallers copy themselves elsewhere and end at once, the end of the
process means nothing. An app counts as gone when its entry is, and only then do its pins go.

## Updating

`shell/update.rs` does it, `core/release.rs` reads what GitHub says. Smooth Desktop looks a minute after it starts and every six hours, unless *Auto-update* is off.
A copy that was built here, with cargo's `.cargo-lock` beside it, does neither: a release would take the place of whatever somebody is working on.

A release counts if it is neither a draft nor a preview, its number is higher, and it has a file `smooth-desktop.exe` in this repository with a
SHA-256 sum. The sum is the one GitHub works out for every uploaded file, and nothing is run before it matches. It guards against a broken download, not
against somebody who can publish releases here; that would take a signature.

A running program cannot be overwritten, but it can be renamed. So:

1. The download goes next to the program as `smooth-desktop.new.exe`, and has to answer `--version` with `Smooth Desktop x.y.z`, the version it was announced as.
   A file for another processor, or one that a virus scanner took away, fails here, while nothing has changed yet.
2. It waits there until nobody has touched the computer for two minutes, and nothing covers a screen, no panel is open and no timer runs. The bar is gone for a moment
   while the versions change places, and nobody should have to see that.
3. The program is renamed to `smooth-desktop.old.exe`, the new one to `smooth-desktop.exe`. Open windows of the explorer go on in the old version; if one of them still
   keeps the file from the time before, that one steps aside as `old2`, `old3`…
4. `smooth-desktop.old.exe --handover` waits for the running copy to end, starts the new one and watches it for 20 seconds. If it ends badly or has no
   windows by then, the names are changed back and the old version starts. The version that failed is remembered and not tried again.
5. The new copy deletes the old files once that is over.

So two things have to stay as they are, because older versions rely on them: the name of the file in a release, and the answer to `--version`.

## Files

In `%LOCALAPPDATA%\Smooth Desktop` (or the folder in `SMOOTH_HOME`):

| | |
|---|---|
| `config.toml` | settings; a wrong value falls back alone, an unreadable file is kept as `config.broken.toml` |
| `todos.json`, `events.json`, `stash.json`, `screen.json` | your data |
| `stash` | the pictures that were copied, and how texts looked |
| `links.json` | the encrypted links that still work, until they end |
| `send`, `share` | files packed for a link, and pictures from a phone; emptied at every start |
| `taskbar.txt` | there only while the taskbar is hidden |
| `update.json` | which version ran last, and one that did not start and was taken back |
| `crash.txt` | the last panic, if there was one; it is not sent anywhere |

Every file is written next to the old one and then swapped in, so a power cut leaves either the old or the new version.

## Trying things

- `smooth-desktop --try` starts beside the taskbar and takes no keys.
- `smooth-desktop --render <view> out.png [light] [top] [pl] [scale=1.5] [wall=picture.jpg]` paints one view with made-up data and no window: `bar`, `home`,
  `month`, `notes`, `start`, `search`, `search-code`, `find`, `find-results`, `find-code`, `find-asks`, `menu-file`, `menu-sound`, `keys-new`, `clips`, `clips-pictures`, `clips-rich`, `clips-colour`, `retouch`, `retouch-text`, `shot`, `quick`, `quick-tiles`, `quick-tiles-order`, `words`, `home-words`, `hotspot`, `project`, `wifi`, `sound`, `weather`, `switcher`, `settings-look`, `settings-about`, `pill-timer`, `mixer`, `mixer-beyond`,
  `pill-headphones`, `pill-headphones-new`, `pill-headphones-gone`, `drop`, `zone`, `zone-links`, `zone-phone`, `zone-code`, `zone-talk`, `zone-over`, `pill-send`, `pill-phone`…
- `smooth-desktop --render layers <folder> <view>…` takes views apart: the content without the glass, icons on their own, and `layers.json` with where it all goes.
  Views can have a value there, such as `pill-volume:0.4` or `search:timer 10`. The pictures of the README are put together from these.
- `SMOOTH_HOME` is the data folder. Two copies with different folders can run at once.
- `SMOOTH_SCREEN=1` uses that monitor only, counted from 0; `1,2` uses both. `SMOOTH_TEST=1` is for automatic checks: the program takes neither the focus nor the clipboard.
- `cargo run -p smooth-platform --example probe -- <part>` prints what the platform layer sees.

## Left out on purpose

- An assistant to chat with: not before 1.0. It needs keys, a renderer for answers, and a good reason to be in a shell.
- Updates in the middle of something: they wait until nobody is there.
- Replacing Win+Tab: Windows has no public interface for it.
- Letting the desktops follow the fingers on the touchpad. We would have to hear every movement on it, all day.
