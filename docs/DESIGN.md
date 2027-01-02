# How Liquidows works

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
control  the Control Center: its own window, thread and shader
platform windows, keys, sound, media, network, notifications, taskbar, tray
shell    state, views, input, and the loop that ties them together
```

`compose` knows nothing about the shell, `platform` draws nothing, and `core` has no Windows in it.

## One screen

Each monitor has a pair of windows covering all of it:

- the **showing** window has no redirection bitmap, holds the tree of visuals and lets every click through;
- the **input** window is invisible and has a region cut to the islands and panels, so clicks elsewhere reach whatever is below.

One pair per screen, however many islands there are, is what makes a pill able to grow into a panel without any window being
resized. With *Floating panels* enabled, the same pair draws the panel separately and leaves the islands in place.
Neither window ever takes part in Alt+Tab, Win+Tab or “show desktop”.

Above the painted content come live window pictures from the window manager (`compose/thumbs.rs`).

## Glass

A `Glass` is a backdrop, a tint, a rim, a shadow and content. All of them are tied by expressions to **five numbers in one property
set**: x, y, width, height, corner radius. The springs run on those numbers. The parts cannot drift apart while the shape
changes, because none of them has a size of its own.

Three backdrops: *live* (blurred windows behind, from the host backdrop brush), *wallpaper* (a blurred picture painted once, the
cheapest that still looks like glass) and *solid* (also used when Windows is told to show no transparency).

The live backdrop shows what is behind the *window*, never the glass below in the same window. So a menu, which opens over panels, has a second
blur between backdrop and tint that takes care of those (`Glass::over`).

### Bare glass

The Glass theme has no colour of its own (`Palette::bare`). Its glass is that of the Control Center, drawn by the same shader (`through` in
`glass.hlsl`), in the bar and in every panel. `control/panes.rs` has one thread per screen for it:

- `Overlay::glaze` says where each piece of glass is, or will be once its spring has settled. The thread draws a picture for that place into a
  swap chain, and `Glass::see` shows it as the backdrop. The compositor goes on moving everything, so the thread never has to keep up.
- The windows are left out of screen captures, or the glass would see itself.
- While nothing changes on a screen Windows hands over no picture of it. The first one is therefore copied the old way (`gpu::fetch`).
- Showing glass counts as a change of the screen too. A small copy of what is under each pane is compared, and only what really changed is drawn.
- With nothing on show nothing runs, and after three minutes the graphics card gets everything back.
- This glass does not need the transparency effects of Windows, which are off while Energy saver is on.

What is glass in the Black theme is exactly this glass. With `look.black = "semi"` that is only the bar: `State::bar_pal` has its colours, `State::pal`
those of the panels. `views::plain` says what is not glass, and there `Glass::close` puts a plain colour over the backdrop. An island that opens into a
panel fades from one to the other, and what is plain needs no picture. With `full` everything is glass, as in the Glass theme.

### Liquid

With bare glass, a pill that comes out alone runs out of the middle of the edge like a drop, and becomes one again (`control/pour.rs`, springs without
any Windows in them). Two shapes melt together: the drop, and what holds it at the edge. On the way `Panes` draws it for every picture of the screen
(`drip` in `glass.hlsl`), cut out, into a swap chain of its own. `Overlay::flows` shows that, and until then and after that the pill is ordinary glass, which at rest
looks the same to the pixel. `Seen::Open` says when there is room for the words. It can turn round at any moment.

`cargo run --release -p liquidows-shell -p liquidows-control --example film` draws moments of it over a picture.

## Control Center

`control` draws itself, in a window and on a thread of its own, because glass that bends what is behind it has to see the screen without
itself. The window is left out of screen captures for that reason, so it is missing from screenshots and shared screens too.

- The screen comes from desktop duplication and is bent, frosted and tinted by one shader (`glass.hlsl`) on the graphics card.
- Each tile is a drop with springs of its own (`jelly.rs`). Drops that come close melt together, because the shader joins their distances
  with a smooth minimum.
- All drops set out from the shape of the block that was clicked (`Source`), and go back to it when it closes.
- The thread stays when it is closed, with about 15 MB. Making window, graphics card and shader anew takes up to a second on a laptop that saves power.

What a click means is decided in `shell/control.rs`. The other pages it leads to are ordinary panels that `layout::corner` puts in the same corner.

A movement has to deliver a picture for every one the screen shows, so while it runs nothing else may take time:

- The screen is read once, before the first picture. It is copied (`gpu::fetch`), because duplication hands over a picture only when something changes, and on a screen that rests that never comes. Windows composes everything twice while somebody reads it and one window is left out,
  so the reading is given up until the drops have arrived. Comparing pictures on the processor also waits until then.
- The thread waits for the swap chain to ask for the next picture, and the drops move by whole beats of the screen.
- The shader draws only around the drops, and gets the distance to them and its direction in one go.
- Everything is made ready after the start (`warm`), and drawn once unseen so that fonts and shader are loaded. Words and picture are prepared when the button goes down (`peek`), and the window is shown meanwhile. From the click to the first picture it takes 50 to 90 ms.

`cargo run --release -p liquidows-control --example pace -- 1200 1020 1450 1072 0 1008` opens and closes it and says how many pictures came late.
The first four numbers are the block, the others the top and the bottom of the free part of a 1920 pixels wide screen.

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
A program with no icon in its file is asked for the one its window shows.

All of them together still take many seconds on a slow computer, and so does the list of apps. Both are kept (`core/kept.rs`): Start shows what was there the
last time, and what is new or older than a week is fetched one by one by a thread that only runs when nothing else does.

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

Windows opens its own Start when Win is released and no other key came in between, so a key without a meaning is slipped in. While some games
run, even minimised, Windows takes no keys from other programs. That is tried out at every press of Win. If it fails, Windows never hears
that Win is down, and what it would have done with Win+E and the like is done by the shell (`Key::Native`). In a game only Win on its own and Alt+Tab
are taken, everything else stays with Windows.

Not everything that changes the volume is a key. A gesture on the touchpad goes straight to Explorer, which shows its bubble. When that window
appears and the volume changes at the same moment, the window is hidden and the pill speaks instead (`core/bubble.rs`). One without the other is
somebody else's business: a program that sets the volume by itself, or the brightness, which has the same window.

## Handing on the keyboard

Start needs the keyboard, so its window is the one in front when something is launched from it. Windows lets a program we start take over from there,
but takes that right back at the next key, and the release of Enter is one. A browser that is running already never had it. The new window would then
lie on top without the keyboard. So whoever starts something says so (`App::expect`), and the first window that is new, or that flashes because it may
not come forward, is brought to the front by us. If the keyboard has moved on in the meantime, nothing happens. If no window comes, the keyboard
goes back to where it was before Start.

## What was copied

`core/stash.rs` keeps the list, `shell/clips.rs` does everything with it. Pictures are saved the way they were copied, each in a folder
of its own, so that the file can have a name that says something wherever it is dragged to. The folder is named after the
picture, so the same one is never there twice. There is room for 60 pictures and 150 other things; what is kept for good does not count.

Pasting is a short wait rather than an action. The thing goes on the clipboard, the window from before gets the keyboard back, and Ctrl+V is only
pressed once that window has had it for a moment and *every key is up*. An Enter still held down would repeat in the other window, and in a chat that
sends the message. If the window does not come, or runs as administrator, it stays with copying, and the pill says so.

A picture counts as a screenshot if it comes from a program that takes them, or right after the keys for one. It then flies from
the pointer to its place in the pill. While the editor of the Snipping Tool is in front, each stroke copies the picture again;
only the last version is worth keeping, so it replaces the one before.

Windows runs a drag in a loop of its own until the button is let go. That loop has a thread for itself (`shell/take.rs`), which borrows the state of the
mouse from ours, or the bar would stand still for as long. Only copying is offered, so no program can take the file out of the list.
The picture on the pointer is ours: Windows draws one only over programs that ask for it, and none on the way there. It leans back from the way it
goes, and a screenshot that nobody took flies back into the pill.

## Taskbar

1. `hide` writes the current state of the taskbar to `taskbar.txt`, then sets it to hide itself and hides its windows. While the file
   exists there is something to put back.
2. The guard process waits for the main one to end, for whatever reason, and puts it back. It is started by an intermediate process that ends at once,
   so it does not belong to the process tree of the main one and “End process tree” does not reach it.
   If Explorer is down at that moment, the guard keeps trying for ten minutes.
3. If both die, the next start (or `liquidows --restore`) finds the file.
4. If Explorer restarts, it broadcasts `TaskbarCreated`. The new taskbar is hidden again.

Whoever asks Explorer for something waits for its answer. That is what the thread `taskbar` is for: the interface only ever leaves a
request there and goes on, even if Explorer never answers. On the way out it waits two seconds, and leaves the rest to the guard.

The bar reserves its strip as an ordinary app bar, so maximised windows end above it. A bar that hides by itself reserves nothing.
When our tray host forwards an app bar message to Explorer, it re-allocates the shared `APPBARDATA` block for Explorer's process and
copies Explorer's updated rectangle back, so in-process, elevated, and third-party app bars work without spawning helper processes.

### Which side

`Edge` says where the bar is, and nothing else may assume that it lies. `along` picks the coordinate that runs along the bar, `far` says whether the
edge is where the screen ends, `upright` whether the bar stands. `layout::islands` makes one row along the bar and turns it in the end; `Flow` in
`views/bar.rs` lays an island out in the same direction. A pill that has something to say lies down even in an upright bar, because words have to be read.

`Setup` has two edges. `Edge::of` says which one an island is at, `both` lists them, and `layout::near` finds the one that a panel belongs to.
Each edge hides and comes back on its own: `Overlay::dock` is the lower one, `side` the upper, and `App::revealed` remembers which one the pointer called.

### The menu bar

`bar.menu` shows the top of the setup as a menu bar (`layout::menu_bar`). It is no place of its own, so nothing else in the settings changes with it. Three islands
come with it and are never in `bar.order` (`Island::BUILT_IN`): `Strip`, the line of glass, which reaches over three edges of the screen so that only its lower rim
shows; `Front`, the program in front and its menus; and `Glance`. What lies on the line has no glass of its own (`Glass::wet`), and on the
bare wallpaper the line has none either (`Overlay::uncover`), only a shade as dark as the picture there is light. `Bar::hide_at` lets it hide by other rules than the dock.

The pill is on its own unless `bar.pill_apart` is off. Then `Overlay::pill` says whether it is out, next to `side` and `dock`: for news, for what has grown out of it, or because
the pointer has called it (`App::called`). Its place in the middle of the line is always kept free, or every song would move the menus.

There is no way to reach the real menus of any program, so ours press keys (`core/commands.rs`), on the way that *Paste* takes: the window gets the keyboard first, and
only when it has it and nothing is held down the keys follow. Ctrl+C would end what runs in a terminal, so there, and in programs made of web pages, which may have one
inside, it is Ctrl+Insert.

## Hiding

What a screen shows of the bar is one of four things (`Side` in `shell/overlay.rs`): all of it, only the pill, only a panel in the middle
of the screen, or nothing. A pure function decides, from whether the bar is unwanted there (a full-screen window, the setting, a window that
reaches it), whether the pointer called it back, whether something of it is open, and whether the pill has something to say.

- The islands are one row in the middle of the screen. A pill that comes out alone takes the middle itself, and slides to its place in the row
  if the rest of the bar follows.
- With nothing to show, the window is hidden too, so the system can hand the screen to a video or a game directly.
- The input window keeps a thread of two pixels along the edge. Touching it lights up the place at once, and 30 ms later the bar comes out
  from there. It leaves once the pointer is 80 units away.
- What is full screen has the edge to itself, without the thread. A video has buttons down there, and in many games the pointer wanders about
  unseen while the mouse turns the view.
- The space between an island and the edge belongs to the island. The pointer that called the bar is right there, so it already points at something,
  and the edge is easy to hit.
- To notice windows that come close, Liquidows listens to the end of every move, and to changes of place only from the thread of the window in
  front: listened to globally, they are reported for everything that moves, the pointer included. A look every two seconds catches the rest.

## Moving windows

A preview dragged out of the bar becomes a card of its own (`Overlay::haul`). It follows the pointer without a spring, on every
screen it touches, so between two screens each shows its part. The outline is where the window will go; no outline means that
letting go changes nothing: over the bar, over the place the preview came from, or on the same screen for a maximised window.

`wins::landing` works that out from the window as it is now, and `wins::move_to` does it. An ordinary window keeps its size,
corrected for the scale of the other screen, and its invisible edges do not count. A maximised one has to be restored first:
Windows keeps it on its screen otherwise. Everything is posted, never sent, so a program that hangs cannot take the bar with it.

The live picture is moved, not registered again, or it would blink with every step of the mouse.

## Notification-area icons

Programs send their icons to the window of class `Shell_TrayWnd`. Liquidows has one of the same name in front of Explorer's, reads each request, and
passes it on unchanged, so Explorer stays up to date and takes over without a gap when Liquidows ends. The layout of those requests is
not documented by Microsoft; the notes of the [ManagedShell](https://github.com/cairoshell/ManagedShell) project (Apache-2.0) were the source.
The parser accepts any bytes without panicking.

### Quitting what is behind an icon

There is no request to quit. Most programs with an icon only hide when their window is closed, and what their own menu says is known to nobody else.
What every program has to be ready for is the end of the session, so `platform/leave.rs` does that in small, for one process:

1. Its windows with a button on the taskbar are closed one after the other, the way the user would, so it can ask about unsaved work. A window that is new
   and stays for 0.7 s counts as a question, and so does one that is still open after 3 s although it listens. Browsers with several windows skip this step,
   because they would remember only the last one closed.
2. All its windows get `WM_QUERYENDSESSION` with `ENDSESSION_CLOSEAPP`, as an installer does through the Restart Manager. One no is enough to stop here,
   and those who agreed are told that nothing comes of it.
3. Then `WM_ENDSESSION`. Once every window has returned from it, Windows may end a program at any time. So whatever is still there after 2.5 s is ended,
   unless it goes on writing to files, which it may for 10 s.

Many programs save inside one of these messages, or after their last window has gone. That is why the messages are sent from a thread of their own with
20 s to answer, and why a program without its windows, or one that does not listen, is never ended here: it is taken to be leaving, and stays if it does not. The same
goes for one that has a window or a dialog on the screen in the end.

A program that stayed is not asked again within a minute: the next click ends it. Explorer has no ✕, because it is the desktop too. Only the process of the icon is
ended, never what it has started, as that may be a game or a document. The tests run all of this against programs of their own that obey, hide, ask, refuse, take
their time or do not listen.

When a program goes, the rows of the list move, and another ✕ may come to lie under the pointer. For 0.7 s after that no ✕ can be pressed. For screen readers
the window of the program is part of the number of its ✕, so an old number finds nothing instead of a neighbour.

## Limits and faces

Plan limits are read, never asked for. `core/usage.rs` turns each source into the same accounts: the files T3 Code refreshes in
`~/.t3/caches` (only the limits; the rest of those files is left alone), the sessions Codex writes down, what Claude Code hands to its status
line, the history the Claude app keeps of its percentages (without when they start over; that is taken from another reading if one knows), and files or addresses in a format of our own. The same account from two sources is one account, with the newer numbers. An
account T3 Code has not refreshed for a day longer than the others is a leftover and is not shown. Numbers, bars and rings say what is left, unless the settings ask for what is used.

The agents of T3 Code come from its database, `userdata/statev2.sqlite`. It is opened read-only and only for the length of one query (3 ms on a
database of 1.2 GB), because T3 Code replaces the file when it tidies up, and only after its write-ahead log has changed. The query asks for
titles and states, never for messages. `core/agents.rs` decides what they mean, by the rules T3 Code applies itself. A database this does not
understand is the same as none.

A click has to go to the program that sent it. `launch` in the original text says what it is about, in words only that program understands, so
`platform/activate.rs` hands it back the way Windows does: to the class the program has registered for that, in the registry, its package or its shortcut. Store apps
without one are started with it. If neither works the program is brought to the front. `examples/sender.rs` shows a notification and says what came back.

### Keeping Windows quiet

Two banners for one message are one too many. Windows has a way to be quiet for a while without do not disturb being on: it does so during a film or a game.
`platform/banners.rs` sets such a moment, by a class of Windows that is not documented (`QuietHoursSettings`); only the first few of its calls are used. It lives in the
memory of a service, so it is never written to the disk, ends with the session, and leaves the user's own do not disturb alone.

- Windows numbers its reasons for such a moment. Ours has the number of one that hardly ever happens, so it can be told from the others.
- A reason of Windows that is stricter or less strict replaces ours, and when it ends nothing holds. Windows says that something changed, and ours is set again, at
  most six times in ten seconds.
- There are two strengths (`Hush` in `core/banners.rs`). The usual one lets through what the user lets through: calls, reminders, chosen apps. `Quiet::shows` knows what
  that is, so that the pill leaves it out. The strict one, for *Calls only in the pill*, lets only alarms through, and is not used while nobody can press the
  pill: on a locked screen, in a game, during do not disturb and focus.
- Windows is only quiet as long as somebody hears its notifications. If access to them is lost or the thread that listens stands still, it may show them again.
- `banners.txt` says that it is quiet for us. The second process and the next start look there, as with the taskbar.

A call is a notification with the scenario `incomingCall`. Its buttons are in the original text, and pressing one hands its words back to the program the way a click
does (`core/toast.rs`, `platform/activate.rs`). The pill keeps it until the program takes the notification away.

WhatsApp sends no notification for a call. It opens a window, and only if that fails it asks Windows. `platform/calls.rs` hears of every window such a program shows. If
it lies above all others, as a call does, a thread of its own reads what is in it by UI Automation, as a screen reader would, and looks again every 400 ms until it no
longer rings. The other windows of WhatsApp are web pages and never read: that would make them work for blind users from then on, which takes a lot of memory.
`core/calls.rs` tells the parts apart by the names they have inside the program, not by the words on them. A button is pressed by UI Automation too. If nothing comes of
it within four seconds the window comes to the front.

With *Calls only in the pill* the window is made clear as air while the pill shows the call: transparent, and clicks go through it. It is neither moved nor closed,
because the program might remember the one and take the other for an answer. Each such window is marked, so that whoever puts the taskbar back finds it and makes it
visible again.

### The drop that is heard

The drop that is heard with the pill is worked out in `core/plop.rs` each time, in some 30 ms on a thread of its own, and forgotten when it has been played. It is a sum of bubbles: each is a
tone that climbs and fades. It is silent whenever the pill has nothing to show: do not disturb, focus, games and full screen.

Windows gives other programs the words of a notification but not its picture. That is in the original text, which Windows keeps in
`wpndatabase.db`; it is opened read-only, with the SQLite that comes with Windows, and only when there is a new notification. That there is one shows in the size and
the time of that file and its write-ahead log: asking Windows for the list takes several calls into another process for every notification in it, which with
50 of them was all the work an idle Liquidows did (`core/looks.rs`). If reading ever stops working, the icon of the app
is shown instead.

The same text can say where a click leads. An address that anybody can open is opened; what only the sender understands is not guessed at, and the app
comes forward instead. A message never puts a window away, as a click on the icon does.

## Uninstalling

Windows has a list of apps and a list of uninstallers, and nothing that ties one to the other. `core/removal.rs` does, by the name without its
version, the program the entry shows as its icon, and the folder. A folder that holds several entries proves nothing, and two entries that fit equally
well are none. Then, and for everything without an entry, the menu leads to *Installed apps* in the settings of Windows.

Packages are removed by Windows directly, games by Steam, and the rest by their own uninstaller. Quite a few of those ask nothing, so Liquidows does, and
names what the entry says: “Git”, not the “Git Bash” that was clicked. As uninstallers copy themselves elsewhere and end at once, the end of the
process means nothing. An app counts as gone when its entry is, and only then do its pins go.

## Updating

`shell/update.rs` does it, `core/release.rs` reads what GitHub says. Liquidows looks for a new version 40 seconds after it starts and every six hours, and tells about each
version once. It never installs anything by itself.

A release counts if it is neither a draft nor a preview, its number is higher, and it has a file `liquidows.exe` in this repository with a
SHA-256 sum. The sum is the one GitHub works out for every uploaded file, and nothing is run before it matches. It guards against a broken download, not
against somebody who can publish releases here; that would take a signature.

A running program cannot be overwritten, but it can be renamed. So:

1. The download goes next to the program as `liquidows.new.exe`, and has to answer `--version` with `Liquidows x.y.z`, the version it was announced as.
   A file for another processor, or one that a virus scanner took away, fails here, while nothing has changed yet.
2. The program is renamed to `liquidows.old.exe`, the new one to `liquidows.exe`.
3. `liquidows.old.exe --handover` waits for the running copy to end, starts the new one and watches it for 20 seconds. If it ends badly or has no
   windows by then, the names are changed back, the old version starts, and says what happened.
4. The new copy deletes `liquidows.old.exe` once that is over.

So two things have to stay as they are, because older versions rely on them: the name of the file in a release, and the answer to `--version`.

GitHub answers “not found” for a repository that is not public. In that case Liquidows asks `gh`, GitHub's own command line tool, if it is installed;
it signs in by itself, and Liquidows never sees a token.

## Files

In `%LOCALAPPDATA%\Liquidows` (or the folder in `LIQUIDOWS_HOME`):

| | |
|---|---|
| `config.toml` | settings; a wrong value falls back alone, an unreadable file is kept as `config.broken.toml` |
| `todos.json`, `events.json`, `stash.json`, `screen.json` | your data |
| `stash` | the pictures that were copied |
| `taskbar.txt` | there only while the taskbar is hidden |
| `banners.txt` | there only while Windows is kept from showing banners |
| `timer.json` | there only during an update: the timer that was running |
| `update.json` | which version ran last, and which one you have been told about |
| `apps.json`, `icons.bin` | the apps and their icons as Windows gave them the last time |
| `claude.json` | the last plan limits Claude Code reported |
| `crash.txt` | the last panic, if there was one; it is not sent anywhere |

Every file is written next to the old one and then swapped in, so a power cut leaves either the old or the new version.

## Trying things

- `liquidows --try` starts beside the taskbar and takes no keys.
- `liquidows --render <view> out.png [light] [pl|ru] [scale=1.5] [wall=picture.jpg]` paints one view with made-up data and no window: `bar`, `home`,
  `month`, `notes`, `start`, `search`, `clips`, `clips-pictures`, `shot`, `quick`, `wifi`, `sound`, `weather`, `switcher`, `settings-look`, `widget-ai`, `pill-timer`, `update`, `updating`…
- `liquidows --render layers <folder> <view>…` takes views apart: the content without the glass, icons on their own, and `layers.json` with where it all goes.
  Views can have a value there, such as `pill-volume:0.4` or `search:timer 10`.
- `LIQUIDOWS_HOME` is the data folder. Two copies with different folders can run at once.
- `LIQUIDOWS_SCREEN=1` uses that monitor only, counted from 0; `1,2` uses both. `LIQUIDOWS_TEST=1` is for automatic checks: the program takes neither the focus nor the clipboard.
- `cargo run -p liquidows-platform --example probe -- <part>` prints what the platform layer sees.

## Left out on purpose

- An assistant to chat with: not before 1.0. It needs keys, a renderer for answers, and a good reason to be in a shell.
- Updates that install themselves: a shell should not restart in the middle of something.
- Replacing Win+Tab and virtual desktops: Windows has no public interface for them.
