# Install the standalone Tether host

The package runs on Apple silicon with macOS 26 or later. It includes the CLI, daemon, MCP helper,
the simulator camera library and browser assets, so the host can run without `Tether.app`. iOS
simulators still use Xcode on the host. Network capture is built in; paired browsers are offered it
only when the host is started with `tether serve --browser-network-capture`.

Install it from the `ldakhoa/tether` Homebrew tap and start the host:

```sh
brew tap ldakhoa/tether
brew install tether
tether serve
```

If Homebrew asks for tap trust, run `brew trust --formula ldakhoa/tether/tether` after tapping.

With Node.js, `npx @tether-cli/tether` starts the same server. Pass a command to use the CLI or
customize the server.

```sh
npx @tether-cli/tether
npx @tether-cli/tether serve --demo
```

Open the pairing link printed by the server. To connect from another computer or phone on the
same network, start the host with `tether serve --network` or `npx @tether-cli/tether serve --network`
and open the printed HTTPS link there. See the
[standalone browser setup](../../Packages/TetherDaemon/README.md#browser-ui) for details.

## Prepare a release

From a clean checkout of the release revision, run `make check` and build the native tools and
browser client with `make standalone`. Host the matching source at the release tag. The archive
includes the packaged Rust dependencies' notices and the JS bundle's licenses.

Pass the final HTTPS download directory to the packaging script.

```sh
Tools/tether-distribution/package.sh https://downloads.example.com/tether
```

The script uses the version reported by `tether --version` and writes two files under
`build/release/browser-cli/`.

- `tether-cli-tether-<version>.tgz` is the npm package and the archive referenced by Homebrew.
- `Formula/tether.rb` pins the download URL and SHA-256 checksum for the tap.

The script creates local files. A release needs the archive at the generated formula's URL,
the formula in the tap, and the archive published under `@tether-cli/tether` in the npm registry.
Publishing the GitHub release publishes the archive to npm: `.github/workflows/npm.yml` downloads
it from the release and runs `npm publish` under npm's trusted publishing, which the package's
settings on npmjs.com grant to that workflow file in this repository. Run the workflow by hand with
a release tag to publish an older release's archive again. `Scripts/publish-npm.sh` publishes the
newest local archive by hand with a token of the npm account that owns the scope, read from
`NPM_TOKEN` or from the login keychain, where `Scripts/publish-npm.sh --save-token` stores it; npm
accepts a token that skips two-factor authentication only for a while longer, so prefer the
workflow.
The archive's `README.md`, the package's page on npm, is `npm-README.md` here.

The Mac app and the `tether` command share one version number, so one GitHub release carries both:
attach the archive to the Mac app's release, tagged `v<version>`, alongside the disk image and the
signed `appcast.xml`, and pass that release's download directory to the packaging script. Keep that
release as GitHub's latest so Sparkle can still fetch its appcast. Releases up to 0.2.1 kept the
archive under tags of its own (`cli-v0.2.1`).

Verify the downloaded package with `brew test tether` and `npx @tether-cli/tether serve --demo` on a
clean Apple silicon Mac. Check that the pairing link opens and that a second device can connect
with `--network`.
