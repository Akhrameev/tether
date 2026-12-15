# Tether without the Mac app

You can run the `tether` CLI, `tether-mcp`, `tether-daemon` and the paired browser UI completely
independently without installing or opening `Tether.app`. The host needs an Apple silicon Mac with
macOS 26 or later, and Xcode for iOS simulators.

What the browser page does is in [Remote control](remote.md), and the commands are in
[The `tether` command](cli.md).

## Install

Install them with Homebrew:

```sh
brew tap ldakhoa/tether
brew install tether
tether serve
```

Or run [the same package from npm](https://www.npmjs.com/package/@tether-cli/tether) with Node.js,
without installing it: `npx @tether-cli/tether` starts the host, and
`npx @tether-cli/tether <command>` runs any other `tether` command.

`tether serve` prints a pairing link for the browser page; add `--network` to open it from another
computer or phone on the same network, or `--tailscale` from one on the Mac's Tailscale tailnet. The
[standalone installation guide](../Tools/tether-distribution/README.md) has the details and how a
release is packaged. To build the same tools from source instead, follow the steps below; the
commands after step 1 then run from `build/standalone/bin`.

## 1. Build the standalone tools

```sh
make standalone          # binaries and browser assets
make standalone-cli      # binaries only
make standalone-web      # browser assets only
export PATH="$PWD/build/standalone/bin:$PATH"
```

Use `make install-cli` to install `tether` and `tether-mcp` in `~/.local/bin` and the daemon
and helpers under `~/.local/share/tether/bin`. For an existing build, run
`Scripts/install-standalone.sh --from /path/to/standalone`. Add `~/.local/bin` to your PATH.

`build/standalone/bin/` contains the daemon, CLI tools and device helpers, and
`build/standalone/driver/` the test runner's project for [real iPhones and
iPads](#real-iphones-and-ipads). The static browser assets are in `build/standalone/web/`. Keep
those directories next to each other for automatic discovery, or point `tether serve --web-root
<path>` at the assets after moving them.
[Daemon guide](../Packages/TetherDaemon/README.md)

## 2. Run the browser UI and CLI together (one command)

`tether serve` starts `tether-daemon` on the MCP Unix socket. When `web/` is alongside the
daemon's `bin/` directory, it also starts the browser page on `http://localhost:48632/` and
prints a pairing link. For a user-local install, put the assets in `~/.local/share/tether/web/`.

```sh
tether serve                                          # browser page on :48632 + CLI/MCP socket
tether serve --demo                                   # try it with synthetic devices, no simulator needed
tether serve --port 48635                             # custom browser port (0 picks a free port)
tether serve --network                                # also serve over LAN HTTPS + print cert fingerprint
tether serve --tailscale                              # also serve over HTTPS on the Mac's tailnet (MagicDNS name first)
tether serve --browser-network-capture                # let paired browsers capture network traffic
tether serve --tunnel                                 # expose browser page via cloudflared quick tunnel
tether serve --public-origin https://sim.example.com  # use an existing HTTPS reverse proxy (e.g. Tailscale Serve)
tether serve --http-port 48630                        # browser page + remote HTTP MCP bridge together
```

With `--tailscale`, the page is also served over HTTPS to machines on the Mac's Tailscale tailnet,
at `https://<name>.<tailnet>.ts.net:<port>/` (the Mac's MagicDNS name) and its `100.x.y.z` address,
with the same certificate and fingerprint as `--network`. `tether serve --tailscale` stops with an
error when Tailscale is not connected on the Mac, since the page would be reachable nowhere it was
asked for. For a certificate browsers trust, put Tailscale Serve in front of the page instead and
pass `--public-origin https://<name>.<tailnet>.ts.net`.

Open the printed `http://localhost:48632/#pair=<code>` (or `Public: https://…/#pair=<code>` with
`--tunnel`) in your browser to mirror and control devices while running `tether` commands in another
terminal. Keep the link private. Anyone with it can pair while the server runs. You can use
the same link for multiple browsers, even hours later. Five failed attempts disable new pairings.
Stopping the server with Control-C invalidates the link and all browser pairings. Use the new
link after restarting.

Manage a running `tether serve` from another terminal. If you set `--socket`, use the same
socket for these commands. Each command supports `--json`.

```sh
tether remote clients             # connected browser IDs, names and fingerprints
tether remote rotate              # print a new private link, keeping existing pairings
tether remote disconnect <id>     # revoke one browser and close all of its tabs' connections
tether remote disconnect --all    # revoke every browser pairing, including offline browsers
```

To remove access for someone who knows the link, rotate first, then disconnect their browser.
Rotation also restores pairing after five failed attempts. For a tunnel or proxy, replace the
old URL's `#pair=…` fragment with the one from the new local link. Keep the new URL private.

Listing requires no prompt. To approve changes in advance, start the server with
`tether serve --allow manage_browser_clients`. This also allows agents with access to that MCP
server to disconnect browsers and request new links. `--allow all` excludes these changes.

When running `tether-daemon --pair` directly, each code pairs one browser. To request more codes
without restarting, allow `start_browser_pairing` and run `tether remote browser`.

```sh
tether-daemon --web --pair --allow start_browser_pairing
# In another terminal whenever you want a fresh pairing link:
tether remote browser
tether remote browser --tunnel
```

To serve the static files from a separate web server, run `tether serve --web-api-only` and proxy
`/config.json` and the `/ws` WebSocket upgrade from the web server to Tether. Pass
`--public-origin https://sim.example.com` to print a pairing link for that deployment.
[Separate web server setup](../Packages/TetherRemote/Web/README.md#serving-the-browser-assets-from-a-separate-web-server)

You can also mount the standalone browser UI inside an existing Vite, Express, Expo or Metro dev
server at `/.tether/` using [`Tools/tether-middleware`](../Tools/tether-middleware/README.md) while
`tether serve` is running.

## 3. Run the CLI and daemon only (without the browser page)

Pass `--no-web` when you only want the CLI and MCP server (approvals are answered in the terminal,
or pass `--detached --allow all` for CI; `--allow` covers only that daemon, and never actions that
erase data):

```sh
tether serve --no-web                          # foreground daemon on the default socket
tether serve --no-web --demo                   # synthetic devices, no simulator needed
tether serve --no-web --device-set /tmp/sims   # isolated CoreSimulator device set
```

Use `tether` from any other terminal:

```sh
tether devices
tether elements --refs
tether tap @e1 --settle
tether record start --index
tether buffer start --seconds 15
tether simulator run -- ./ui-tests.sh
```

When `tether` or `tether-mcp` runs outside `Tether.app`, it automatically finds and launches the
sibling `tether-daemon` (or `$TETHER_DAEMON`, or `tether-daemon` on `PATH`) whenever no daemon is
listening yet. To isolate a run on its own socket and disable auto-launch:

```sh
export TETHER_MCP_SOCKET=/tmp/tether-standalone/mcp.sock
export TETHER_MCP_NO_LAUNCH=1
tether-daemon --detached --allow all
```

## Capture network traffic without the app

The standalone host has the same capture proxy as the app. The `tether network` commands and the
`network_*` tools work against it, and `network_start` asks in the daemon's terminal first (or pass
`--allow network_start`):

```sh
tether network start
tether network requests
tether network request <id>
tether network har --path traffic.har
tether network stop
```

It signs HTTPS with a certificate of its own, kept in the daemon's state folder
(`~/Library/Application Support/Tether/standalone`, or `--state-dir`), which starting a capture
adds to a simulator's or a rooted emulator's trust store; the Mac's keychain is not touched.

On iOS simulators, Tether first sets the proxy inside that simulator only, leaving the Mac's
proxy unchanged. This captures new connections from apps that use the system proxy, including
Safari and `WKWebView`. If a runtime does not allow that setting, Tether falls back to routing
`URLSession` in apps launched after capture starts, without Safari or web views. Relaunch an app
if its requests are missing. Stop capture or quit the daemon to restore the simulator's proxy.

Paired browsers are not given capture unless the host is started with
`--browser-network-capture`: what it records includes the passwords and tokens apps send.

## Settings without the app

The standalone host has the two of Tether's settings that change what it does itself, kept in
`Settings.json` in its state folder: Slim Simulators (on unless you turn it off: the simulators it
boots start without optional background services) and Recording Format (`mp4` or `mov`). The
settings that belong to the app's window are not there, and neither is diagnostics export.

```sh
tether settings
tether settings set recording_format mov
```

An agent's or a command's change asks in the daemon's terminal first, as in the app; a paired
browser reads and changes the same two settings without being asked, since pairing it was the
consent. The settings only the person changes in the app (Safety, Automation, remote access and
the like) cannot be changed from either.

## Real iPhones and iPads

`tether serve` lists the iPhones and iPads paired with the Mac beside the simulators and emulators,
for the browser page, the `tether` command and agents. A device must have Developer Mode on and be
unlocked.

Mirroring needs nothing more. Over USB the live screen stream, about 60 frames a second, is behind
camera access, and macOS gives that to the app the host runs in (Terminal, for instance), not to
`tether` itself. Run `tether serve` in a terminal once and allow the prompt. A host started without
a terminal, or one whose app was refused, mirrors with screenshots, which is much slower, and says
so once when it starts; allow the app in System Settings ▸ Privacy & Security ▸ Camera and start the
host again.

A device is only mirrored until you set up control of it, naming the device:

```sh
tether control on "Test iPhone"                     # let Tether control this device
tether control on "Test iPhone" --team ABCDE12345   # and install the test runner, signed with your team
tether control off "Test iPhone"                    # stop controlling it, and remove the runner
```

- Touches, keys and buttons go to the device's own input service, live, as on the Mac app: nothing
  is installed and no team is needed. `tether control on` opens that service once to check it, and
  its answer says what works without a team.
- With live accessibility, `describe_ui` works without a signed runner after you grant control.
  Reading the UI on other devices, identifying the foreground app and typing arbitrary text
  need Tether's test runner on the device, built with Xcode and signed with your Apple
  developer team, as the Mac app's optional Test Runner step does. With a team, `tether control on`
  answers as soon as live input works and the host builds and installs the runner in the
  background; those requests wait for it, or say why it failed. Without a team nothing is
  installed and they fail at once, naming `tether control on <device> --team <team ID>`, which adds
  the runner later. On a device whose input service cannot be reached, `tether control on` needs a
  team, builds, installs and starts the runner before it answers, and the runner carries the input
  too.
- The team comes from `--team`, or from `TETHER_DEVELOPMENT_TEAM` where `tether serve` runs.
  `--bundle-prefix` changes the runner's bundle identifier prefix (`dev.tether.driver.<team>` by
  default). Both are remembered, with the devices that have control, in `DeviceControl.json` in the
  host's state folder.
- The host asks in its terminal every time, even when started with `--allow all`. The runner's
  first build takes a few minutes, so raise the command's `--timeout` if it gives up first.
- The runner's project comes with the tools, in `driver/` beside `bin/`; the host builds a copy of
  it in its state folder.
- Until control is set up, a touch on the browser page shows why nothing happened, and `tether` and
  agents get the same reason: run `tether control on <device>`. Agents have the matching tools,
  `set_up_device_control` and `remove_device_control`, which they use only when you ask.

## Host Android emulators and connected devices

`tether serve` discovers both Apple and Android devices by default. Use `--android-only` for a
host that serves Android emulators and authorized USB or wireless debugging devices.

```sh
tether serve --android-only --boot-avd Pixel_9_Pro_Fold
tether serve --android-only --no-web
tether serve --android-only --web-api-only
```

Use an installed AVD's ID from `tether devices`. Repeat `--boot-avd` to queue several emulators
at startup, or boot them after startup from the browser's device list or with
`tether boot <avd-id>` in another terminal. For the separate web server, use the same
`/config.json` and `/ws` proxy setup as above.

Tether finds the Android SDK through `ANDROID_HOME`, `ANDROID_SDK_ROOT`, or
`~/Library/Android/sdk`. Use the emulator package and a system image for AVDs and platform-tools
for connected devices. The standalone binaries include the Android mirroring and input helper
when the Android SDK build tools and a JDK are available at build time.

Tether normally streams inline frames over gRPC. If the emulator exits when mirroring starts,
run `TETHER_ANDROID_EMULATOR_TRANSPORT=adb tether serve --android-only --no-web`. This omits
`-grpc` on launch and skips gRPC on attach, using the H.264 helper or `screencap` over ADB.
Features that require gRPC, such as snapshots, are unavailable in this mode. Set the variable
on the host, not the CLI client. The other values are `packet` (the default) and `mmap`
(opt in to shared memory only on emulator builds known to support it reliably).

## 4. Connect an MCP agent without `Tether.app`

Point your agent directly at the standalone `tether-mcp` binary. With Homebrew it is
`$(brew --prefix)/bin/tether-mcp`:

```sh
claude mcp add --scope user tether -- "$(brew --prefix)/bin/tether-mcp"
codex mcp add tether -- "$(brew --prefix)/bin/tether-mcp"
```

From a source build:

```sh
claude mcp add --scope user tether -- "$PWD/build/standalone/bin/tether-mcp"
codex mcp add tether -- "$PWD/build/standalone/bin/tether-mcp"
```

With only Node.js, the npm package (version 0.4.2 and later) runs the same helper:

```sh
claude mcp add --scope user tether -- npx -y @tether-cli/tether@latest tether-mcp
```

Or pass `TETHER_MCP_SOCKET` (and optionally `TETHER_DAEMON`) in the MCP client environment to talk
to a pre-started daemon.

When nothing listens on the socket, the helper starts `tether-daemon` in the background, with no
terminal to ask in, so it refuses the tools that ask first (installing an app, opening a URL and
the like). Start `tether serve` in a terminal before the agent to answer them there.

### From the plugin directories and the MCP Registry

From version 0.4.2, the npm package is listed as `io.github.ldakhoa/tether` in the
[MCP Registry](https://registry.modelcontextprotocol.io), from which MCP clients install it and
run `npx @tether-cli/tether tether-mcp`. The repository is also a Claude Code plugin with the MCP
server and the agent skill:

```sh
claude plugin install tether --marketplace ldakhoa/tether
```

These entries run the npm package, so they need Node.js. With the Mac app installed they reach
`Tether.app` when it is running, since both use the same socket; to have the agent start the app
rather than the standalone host, point it at `/Applications/Tether.app/Contents/MacOS/tether-mcp`
instead (see [Connecting an agent](../README.md#connecting-an-agent)). With Homebrew,
`tether-mcp` is on your PATH and needs no Node.js.

## 5. Use the CLI from another machine

Run an authenticated HTTP MCP bridge beside the standalone daemon on the Mac (with or without the
browser UI):

```sh
tether serve --no-web --http-port 48630        # CLI/MCP bridge only; prints local URL and bearer token
tether serve --http-port 48630 --tunnel        # browser UI tunnel + loopback HTTP MCP bridge
# Or expose any running daemon over HTTPS with cloudflared:
tether tunnel
```

On the remote machine (macOS or Linux):

```sh
export TETHER_AUTH_TOKEN="<printed token>"
tether connect <url>
tether devices
```
