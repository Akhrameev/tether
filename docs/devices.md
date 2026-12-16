# Devices: what works where

What Tether can do with each kind of device, cell by cell. The README has a
[shorter version of this table](../README.md#what-works-where); this one is the reference, and the
sections below it say how simulators, emulators and foldables are managed.

| | iOS simulator | Real iPhone or iPad | Android emulator | Real Android device |
| --- | --- | --- | --- | --- |
| Mirror, screenshots | Yes | Yes (the Mac app also plays audio when the USB stream carries it) | Yes (gRPC or 60 fps H.264) | Yes (60 fps H.264 agent over ADB) |
| Touch, keys, buttons, the screen as text | Yes | After Set Up Control…, or `tether control on` without the Mac app (below); the screen as text uses live accessibility when available or a signed runner | Yes (multi-touch, fingerprint sensor) | Yes (multi-touch) |
| [MCP tap by intent](../Core/README.md#tap-routing) | Local matching and optional Jev button selection for one test app (Mac or browser Settings → Agents → Jev) | Local matching with a UI tree | Local matching | Local matching |
| CLI from another machine | Via `tether tunnel` | Via `tether tunnel` | Via `tether tunnel` | Via `tether tunnel` |
| Apps and crash reports | Yes | Yes | Yes | Yes |
| Logs | Yes | Not yet | Yes | Yes |
| Device settings, simulated location | Yes (volume is the simulator's own, on top of the Mac's; 0 mutes it) | Yes | Yes (appearance, text size, reduce motion, slow animations, contrast, colour filters, volume, location & routes, battery, network speed & latency, cellular state, incoming calls & SMS) | Yes (appearance, text size, reduce motion, slow animations, contrast, colour filters, volume) |
| Liquid Glass | Clear/Tinted or opacity, as reported by Xcode | Opacity, on supported versions of iOS and iPadOS | No | No |
| Network capture | [App Metrics](../Packages/TetherNetworkMetrics/README.md) or [automatic proxy](standalone.md#capture-network-traffic-without-the-app), including Safari and web views when the simulator allows its proxy to be set | You set the proxy and trust the certificate on the device; Tether lists the steps (a browser cannot start it) | Routed automatically | Routed automatically via `adb reverse` (a browser cannot start it) |
| Rotate | Yes | With CoreDevice orientation support or a signed runner | Yes | Yes (via `user_rotation`) |
| Rename, delete | Yes (Mac app, browser page and agents) | No | Yes, and wipe its data while shut down (Mac app, browser page and agents; agents must ask you before deleting or wiping) | No |
| Edit hardware settings, duplicate | Clone or erase while shut down | No | While shut down (Mac app, browser page and agents) | No |
| Snapshots | No | No | While running: list, save, load and delete (the browser page lists and saves only; agents must ask you before loading or deleting) | No |
| Foldables | iPhone Duo, with Xcode 27 or later | iPhone Duo: read-only Cover/Inner tracking | Book & flip foldables (dual-display & sub-region), hinge angles & 3D bend; WebGL2 in the browser for book foldables | Live posture & Cover/Inner tracking, 3D bend; WebGL2 in the browser for book foldables |
| Build & Run | Xcode projects | Xcode projects | Android Gradle projects | Android Gradle projects |
| App actions | Push, rich permissions (TCC, notifications, location) & listing, status bar, keychain, CA debug overlays, memory warning, media import, Unicode paste | No | Permissions, status bar (Demo Mode), memory warning, media import, Unicode paste | Permissions, status bar (Demo Mode), memory warning, media import, Unicode paste |
| Simulated camera and microphone | Separate front and rear files, Mac camera, placeholder, preview mirroring, movie recording and PCM WAV input for supported capture APIs | No | No | No |
| Enroll and simulate biometrics | Face ID or Touch ID on supported models | No | Fingerprint touch | No |
| Change time zone | New processes until reboot | No | Yes | Yes |
| Toggle radios | No | No | Wi-Fi, mobile data, Bluetooth and airplane mode where supported | Same, subject to shell permissions |
| Clear one app’s data | Developer-installed apps | No | Yes | Mac app, CLI and MCP |
| Manage contacts, clear photos, inspect delivered notifications | Yes, subject to runtime support | No | No | No |
| Split View | Supported iPads and iPhone Duo | With the necessary control and accessibility services | No | No |
| Web view tools and Web Inspector | Yes | No | No | No |
| View Inspector | Views and constraints of apps Tether relaunches for inspection, or that include LookinServer; accessibility elements of others; in the browser page, apps that include LookinServer and accessibility elements | Accessibility elements, once control is set up | Accessibility elements | Accessibility elements |
| An app's files | Yes | No | Debuggable apps | Debuggable apps |
| Send and Get Clipboard (below) | Yes (Xcode may also sync the pasteboard with the Mac's) | Yes, with nothing installed | Yes | Yes, through Tether's ADB agent |

## Device controls in the Mac app

- In **Accessibility → Elements**, check a state, scroll to an element, drag between two
  elements or set a horizontal slider. Use a label or `#identifier`. The Action menu also
  offers two-finger gestures, key sequences and Apple hardware keyboard layouts.
- In **Device Settings**, choose **Connectivity** for Android radios or **Time Zone** to
  change the device clock’s time zone. Connect a wireless Android device over USB before
  turning Wi-Fi off or airplane mode on.
- On an iOS simulator, **Device Settings → Biometrics** lets you enroll a supported sensor
  and send a matching or nonmatching scan when an app asks. **Simulator Data** in the same
  tab lets you manage contacts, import a vCard or clear the photo library.
- In **Apps**, open an app’s menu for **Clear App Data…** or **Delivered Notifications…**.
  Clearing a simulator app’s data leaves its Keychain items and shared app groups intact.
- In **App Actions → Camera and Microphone**, choose **Set Up…** beside **Input Files**.
  Choose separate camera files or a PCM WAV recording. See [supported capture APIs](../Packages/TetherSimulator/SimCamera/README.md).
- For **Split View**, open **Device Settings** on an iPad or on an unfolded iPhone Duo
  in landscape. Use **Status** to inspect the layout and **Arrange** to move an app.
  Some actions use English system menu labels. On physical devices, window identification
  may require an updated test runner.

The [browser page](remote.md) offers a subset of these controls. The
[CLI guide](cli.md#targeting-elements) includes examples and explains how to save and replay steps.

## The clipboard

A device's pasteboard is its own. While the mirror has the keyboard, Command-C, Command-X and
Command-V reach the device as keystrokes, so copy and paste work within the device as they do on it.
On a device Tether cannot type on, Command-C copies the screen as an image instead, as **Edit ▸ Copy
Screen** always does. **Edit ▸ Send Clipboard** (Option-Command-V) puts the text on the Mac's
clipboard on the device's pasteboard, without pasting it, and **Edit ▸ Get Clipboard**
(Option-Command-C) puts the text on the device's pasteboard on the Mac's clipboard. Only text moves.

| | How Tether reaches the pasteboard |
| --- | --- |
| iOS simulator | `devicectl device pasteboard copy` and `paste` |
| Real iPhone or iPad | The same, over CoreDevice's connection: no runner and no Set Up Control… |
| Android emulator | The emulator's gRPC `setClipboard` and `getClipboard` |
| Real Android device | Tether's ADB agent, as the shell user |

Agents use `paste_text` with `insert` false to write it and `get_pasteboard` to read it; the first
read asks you, since a real device's pasteboard may hold a password. From a shell,
`tether clipboard get`, `tether clipboard set <text>` and `tether clipboard send` (the Mac's
clipboard) do the same. The browser page has **Send Clipboard** and **Get Clipboard** in More
Actions, which use the browser's clipboard, and the clipboard of the computer it runs on.

## Real iPhones and iPads

A real iPhone or iPad must be paired with the Mac, have Developer Mode on and be unlocked.
Controlling one (touch, typing, buttons, reading its screen as text) starts with Set Up Control….
Touches and hardware buttons (Home, lock, Siri, volume, the App Switcher) then go to the device's
own input service, over the connection CoreDevice keeps to it on USB or Wi-Fi, and nothing is
installed for them: each touch reaches the device while the finger is still down here, with up to
two fingers. When the device offers that service, setting up asks only for your consent and
checks that the service opens: no developer team, no Xcode and no Enable UI Automation.

On a device with live input, Tether checks for a separate accessibility service after you grant
control. When available, it reads the screen as text without installing a runner. If a read fails,
Tether can fall back to a configured UI-test runner. Floating iPad windows may need that fallback
when the device cannot report the window’s screen coordinates reliably.

The test runner is also needed to identify the foreground app and to type arbitrary text beyond
the selected hardware layout. To add it, choose a developer team in Control Settings. Tether builds
the runner with Xcode, signs it and installs it in the background. On a device without the live
input service, setup requires a team and starts the runner before it finishes.

Keys go to the input service first, with or without a runner, so modifiers are held as on the Mac
and shortcuts such as ⌘A reach whatever has focus. Normal typing uses the US layout and
the runner handles the remaining text. For explicit hardware input, match the device’s layout
with `tether type --layout` or **Accessibility → Elements → Type with Layout**.
The runner types only
into the app it takes for the one in front, so with the input service unreachable, a text field
may need a tap in the mirror first. The
runner plays a touch once the last finger lifts, as the whole gesture with its path and timing, so
a scroll keeps its speed and curve and flings when released fast, and a pinch moves both fingers;
it lands a moment after it ends in the window, and a second gesture plays after the first. When an
update of Tether changes the runner, it is built and installed again the next time it starts. The
inspector's Input row says which way input goes ("Live · CoreDevice HID", the runner, or both).
Over USB its mirror is the live screen stream macOS offers for connected iPhones and iPads, about
60 frames a second, which macOS puts behind camera access and asks about once. Over Wi-Fi, or
without that access, the mirror is a series of screenshots and much slower.

If the USB stream includes sound, Tether plays it through the Mac's audio output while the device
is open in a mirror window or on the canvas. Adjust the volume on the Mac. Screenshots carry no
audio, and the preview doesn't add sound to recordings or remote streams.

When the screen turns off, the Mac window and device canvas hide the last frame. **Wake** presses
Home. Once a fresh lock screen arrives you can tap and swipe it. If USB video pauses, Tether tries
screenshots instead. Audio playback is independent of the lock screen.

On a device with control set up and live keyboard and button support, choose **Unlock…** to press
Home and open a numeric keypad on the Mac, even if the mirror doesn't show the device's keypad.
Click one digit at a time. Tether checks that the device still requires a passcode before sending
each key. It doesn't save the passcode or retry it. The device decides whether to unlock, and the
keypad closes when it does. If the device doesn't accept keys, requires the first unlock after
a restart, or uses a passcode with letters, unlock it on the device itself.

Without the Mac app, `tether serve` lists, mirrors and controls real iPhones and iPads the same way
(see [Tether without the Mac app](standalone.md#real-iphones-and-ipads)). It only mirrors them until
you name a device to `tether control on`, which lets Tether control that device alone (and
installs the runner on it only with `--team`, or where the input service cannot be reached); `tether control off` takes control away again. Camera access for the live USB mirror belongs to the app the
host runs in, such as Terminal.

When a device refuses input, the Mac app writes why to the system log (category `RemoteInput` for
the browser page and the iPhone app), and the browser page and the iPhone app show the reason once,
not once per touch.

## Real Android devices

A real Android device (phone, tablet, book foldable or flip foldable) works over USB or Wireless
Debugging once USB debugging is enabled and authorized. Tether connects to the local ADB server and
streams H.264 video decoded with VideoToolbox alongside binary multi-touch and keyboard injection.

## Managing simulators and emulators

Create, rename, boot, shut down and delete simulators and Android emulators without opening Xcode
or Android Studio, in the Mac app, from a row's context menu in the browser page, and for agents
(who must ask you before deleting).

For a shut-down Apple simulator, choose **Duplicate…** on the Mac or **Clone…** in the
browser to copy the device, including its apps and data, under a new ID in the same device
set. Erasing content and settings keeps the original ID. Both interfaces ask you to confirm
an erase, and an agent must ask each time.

An emulator can also start with a cold boot, without the state it saved when it last stopped, have
its apps and data wiped once it is shut down (agents must ask you first; the browser page asks in
its own dialog), and show its AVD folder in Finder.

While it is shut down, Edit… changes its name, memory, processor cores and boot option (quick or
cold) for its next start, and Duplicate… copies it with its apps and data under a new name and AVD
ID, in the Mac app, from the row's context menu in the browser page, and for agents without asking.

## What the Device Settings tab adds for an Android emulator

Beside the settings every device has, the tab shows an Android emulator's battery (level, charger,
status, health), the speed and latency of its whole network link, and its cellular radio (data and
voice state, signal strength), and makes calls and text messages arrive on it. It also lists the snapshots
of a running emulator: save its state under a name, load a snapshot back or delete one, each after
you confirm it.

## The device canvas

In the Mac app's main window, Canvas in the toolbar (or View > Show Canvas, Shift–Command–C) puts
several devices side by side on one dotted surface. Each is a live mirror in its frame and takes
clicks, touches, typing and the device's own gestures where it stands. Device windows and the
compact window have no canvas.

- **Which devices.** The canvas keeps its own list. The first time it opens with nothing on it,
  it takes the devices that are running, up to four. The + button under the canvas, the View
  menu's Add Device to Canvas, and Add to Canvas in a sidebar row's context menu or the Device
  menu add more: a running device is added as it is, and a stopped simulator or emulator chosen
  from + is started and added. A device dragged from the sidebar onto the canvas is added where
  it is dropped. A device on the list that is not running shows Start. Remove from Canvas takes
  one off: it is in the same menus, and the small button beside the name of the selected device,
  or of the one under the pointer, does the same. A device that no longer exists drops off by
  itself.
- **Menus and keys.** A right-click on a device's name offers Open Alone, which leaves the canvas
  for that device, Start for a stopped simulator or emulator, and Remove from Canvas; a
  right-click on the empty space offers Add Device, Arrange Devices and Zoom to Fit. After a click
  on a name or on the empty space the canvas has the keyboard: Delete removes the selected device,
  the arrow keys select the one before or after it, and Return or Space gives the keyboard to the
  selected device. A click on a device itself also gives it the keyboard, and keys are then typed
  on it.
- **Layout.** Arrange (beside +, or View > Arrange Devices) puts the devices in one row at their
  relative physical sizes with even gaps. Drag a device's name to move it; drag the handle at the
  selected device's corner to resize it, keeping its proportions. Turning or folding a device
  keeps its centre and size. Positions and sizes are kept between launches.
- **Moving around.** Zoom and pan apply to the whole canvas. The zoom control and the View menu's
  zoom commands zoom it, Zoom to Fit shows every device, and Actual Size and Physical Size centre
  the selected one. Pinch or scroll with Command held to zoom about the pointer; scroll or drag the
  background to pan, or hold Option–Command and drag from anywhere. Over a device, scrolling,
  pinching and the Digital Crown go to the device.
- **Selection.** Clicking a device selects it (and is a touch on it), and clicking the empty space
  selects nothing; dragging there pans and keeps the selection. Selecting a device on the canvas
  in the sidebar selects and reveals it there, and selecting one that is not on the canvas leaves
  the canvas. The keyboard, paste and copy,
  Capture Keyboard, Type Text, dropped files, the design overlays, the inspector, the bar under
  the canvas and the notices all belong to the selected device, which is drawn with an accent
  outline and name.
- **Cost.** Every device on the canvas is a live mirror, with the same cost as showing it in its
  own window: simulators share the frames they draw already, while Android devices and real
  iPhones and iPads decode their full-resolution video for each one. Panning only moves the
  mirrors; zooming redraws them at the new size. Tether cannot ask a device for a smaller stream,
  so several Android or real devices together use more processor time than one.

## iPhone Duo

- On supported physical devices, **Device → Open in Device Hub** opens Apple's live viewer
  in a separate Mac window. Connecting a cable does not launch it. Close that window to stop
  the viewer. No iPhone app or extension is needed. This does not change Tether's video source.
- Fold or unfold a physical Duo by hand. Tether follows the active built-in screen and reports
  Closed or Open, not the exact hinge angle. On USB the Mac app and standalone `tether serve`
  first request live HEVC video for that panel over the paired CoreDevice tunnel. This needs
  compatible Xcode components, not an open Device Hub window. Connecting the cable alone
  does not start a stream. Mirroring can temporarily interrupt camera or microphone use.
  Tether releases its stream when the last viewer leaves or the active panel changes.
  If live streaming is unavailable, Tether tries a matching Mac capture source, then driver
  JPEGs or per-display screenshots. Explicit screenshots still use the original PNG.
- An iPhone Duo simulator folds and unfolds from the bar under the mirror: Closed, Partially Open
  or Open, or any hinge angle with the slider that takes the buttons' place while Option is held.
- On a foldable with an adjustable hinge, **Device → Posture → Hinge Timeline…** plays
  2–32 angles over up to one minute. Start at 0 ms. A display switch can delay the next
  angle. In the browser, **Device Settings → Fold Sequence** offers presets.
- With its frame shown, a Duo is drawn with Xcode's own model of the device, read from the Xcode
  the simulators run from, and folds, unfolds and turns between its screens as in Device Hub, at
  one scale open or closed. Without that model, an open Duo is drawn bent at its hinge. The
  mirror shows whichever screen is lit, the cover or the inner one, the right way up.
- The simulator takes from a tenth of a second to about two seconds to draw on a screen it has
  just turned on, more the longer that screen was off. Until it does, the Mac window shows that
  screen dark, as Device Hub does. The browser page shows what the screen showed when it was last
  on instead, once Tether has seen that screen on since it began showing the simulator.
- Clicks, touches and the screen as text follow the screen that is lit, so a tap lands on the
  point drawn under the pointer on either half.
- Agents and scripts fold it too (`tether fold half-open`, or a hinge angle in degrees) and are
  told which screen is in use. Folding needs Xcode 27 or later.
