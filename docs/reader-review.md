# M1.3 · Offline reader review

## What the preview renders

The [fake provider](../crates/providers/fake/src/lib.rs) adds local resources only when a client requests the corresponding account and message ID. The CLI and desktop share that detail response. List, search and header update paths do not carry the newsletter or attachment preview.

- **Personal 5, The winter issue.** The [HTML fixture](../fixtures/winter-issue.html) references a remote image, a pixel, a stylesheet and a CSS background. The [Rust extractor](../crates/mail/src/sheet.rs) parses HTML and returns only heading text, paragraph strings and an image-blocked flag. Nested links contribute text only. Sender attributes, styles, URLs and markup are never used as rendering instructions. The [Qt sheet](../apps/desktop/qml/Newsletter.qml) uses plain text and the light palette in every theme.
- **Fallback.** Unsupported body structures, missing required content, input over 64 KiB, more than 32 paragraphs or excessive inline nesting leave the original plain body available. The plain-text switch also works on a supported newsletter. Switching conversations resets it.
- **Work 1, Winter field notes.** Preview opens a bundled illustration for the fictional Cover.jpg attachment. The file name is display text. The 2.4 MB size describes the fictional file. The preview never opens a sender-supplied path or downloads the file.

The [Qt request policy](../apps/desktop/platform/offlinenetwork.h) permits only local qrc and data GETs through the QML network manager. This is an additional check for the preview. It does not sandbox a browser or observe all process traffic. General HTML layout, WebEngine isolation, remote-image exceptions, tracker settings, clickable sender links and arbitrary attachment decoding remain outside this demonstration.

## Evidence

Tested on macOS 27.2.1 arm64 with Qt 6.12.1, offscreen software rendering and an isolated mailbox. Run `bin/build`, then run the following from the checkout.

```sh
mkdir -p build/reader
QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software QT_QUICK_CONTROLS_STYLE=Basic \
  PLUNDER_READER_CAPTURE="$PWD/build/reader" build/plunder_tests offlineReader
```

The [native test](../tests/ui.cpp) substitutes a loopback listener for the fixture host. Opening the message, opening and closing the cover preview, toggling plain text and displaying a draft containing literal image markup produced **zero connections** and zero external QML request attempts. A separate deliberate HTTP request returned ContentAccessDenied, incremented the denial counter once and left the listener at zero. A passing run measured 209 ms from opening the test window to grabbing the first loaded reader frame and 54 ms from newsletter selection to frame capture. These include Qt test polling and exclude service startup.

The [Html-Dark reference](../design/wireframes/Html-Dark.html) was compared with the Qt capture at 1100 × 800 in Tokyo Night. The sheet uses a white surface, dark text, 24 px padding and a centered heading. The preview keeps the conversation list at this width per the responsive layout rules. The reference illustrates an approved sender. The preview shows the blocked state, omits the image and external action, and offers plain text. The native test also checks the sheet width at 640 × 480. Linux rendering and network behavior still need native verification.

## Offline reading settings

On Omarchy x86-64 with Qt 6.12.1 offscreen, the Tokyo Night Accounts view
was compared with [Preferences → Accounts](../design/wireframes/Prefs-Accounts.html?theme=tokyo-night)
at 1100 × 800. The connected account uses a separate Sync settings sheet.
The reference shows inline account controls and has no matching sheet.
The seven-day field, explanation and actions fit at 640 × 480. The Qt test
checks initial focus, focus on invalid input and keyboard save. macOS remains
unverified.

## Connected mail

The connected reader uses a separate path from the sample newsletter. Gmail, JMAP and IMAP
look for HTML during automatic inbox downloads and on-demand reads. The encrypted provider database stores a sanitized fragment
alongside the original plain alternative or text extracted from HTML. Search and replies
continue to use text. Reopening cached mail does not require a network request.
**Check for HTML…** below the sender requests the HTML part directly when no sanitized HTML is cached.
Missing plain parts do not block this request. The existing text and attachment numbering survive the check.
The connected reader shows transient results in one dismissible toast above the reply controls.
Repeated notices share a count and the queue holds up to two additional notices.
Errors take priority over confirmations. The toast yields to a time-limited Undo action.

The [Rust reader](../crates/mail/src/reader.rs) rebuilds headings, paragraphs, lists, tables,
quotes and simple inline formatting. It accepts a small set of colors, sizes, alignment,
weight and spacing declarations. It strips active content and URLs from displayed markup,
preserves link text and substitutes image descriptions. The provider stores image references separately
in encrypted SQLite for the matching account and message. The HTML path accepts UTF-8 input
up to 1 MiB, with limits on depth, node count and output size. Unsupported alternatives
leave plain text available.

The [desktop adapter](../apps/desktop/platform/mailrenderer.cpp) serves the current document
through an opaque URL on a dedicated off-the-record WebEngine profile. The profile blocks
all requests except main-frame and image reads of the private scheme. The handler accepts only
the current opaque document URL and its approved raster URLs. The [view](../apps/desktop/web/MailWebView.qml)
disables scripts, plugins, local file access and external navigation. Builds without WebEngine retain the
structured newsletter and plain-text paths.

The synthetic liveMailbox test checks the Mac dark reader at 1100 × 800 against Html-Dark,
including visible content, switching to plain text and back using Space, and fallback when
a deliberate loopback navigation bypasses the view check. The listener received zero
connections on Apple Silicon. The connected reader keeps its list pane. The wireframe's
approved remote photo is omitted and the notice says images are blocked. Native Linux
rendering and packaged helper deployment remain unverified.

## Remote images in connected mail

**Show once** requests images for one message. The encrypted profile stores
the resulting PNGs with a 64 MiB budget for encoded data across accounts.
Reopening the message uses the saved images without a second network request.
Switching messages or locking revokes the temporary URLs. Reopening creates new ones.
The oldest entries expire first. Replacing the document, changing the connection
or enabling stricter pixel protection can also make an entry unavailable.
When blocking is on, a cache miss requires another explicit request.
Automatic requests made with blocking off do not populate this cache.
The shield opens the two independent settings in Privacy and security. Both protections default
to on. The profile’s `settings.toml` stores these two booleans under `[reading]`. Loading an ordinary
image may identify the reader. The pixel filter skips obvious tiny or hidden images and likely
tracking URLs before requesting them. A size check after decoding cannot undo a request.

The [image worker](../crates/providers/live/src/images.rs) accepts HTTPS on port 443 with
public IPv4 destinations, without proxies, redirects, authentication or cookies. It checks
the addresses handed to the connector. It limits requests to 32 references, 3 MiB per response,
a 12 MiB transfer and output budget and a 12-second scheduling window. Individual requests
time out after four seconds. Static PNG, JPEG, WebP and GIF frames are decoded with dimensions
limited to 4096 per edge, six million pixels per image and 16 million pixels per message, then encoded as PNG for the reader. Inline CID,
SVG and CSS background images are unsupported. Older cached documents need **Show once**
to fetch a new copy with image references.

### Image isolation on Linux

On Omarchy 4.6.3 x86-64 with Qt 6.12.1, the offscreen
[`liveMailboxImageIsolation` test](../tests/ui.cpp) in `78ccfb8` rendered an approved
PNG through sandboxed WebEngine. While locked, a second view on the same profile
could no longer load the document or the raster URL. The fixture then wrote a
valid image response and delayed process exit. Switching accounts with the same
message ID discarded the response and revoked the first URL. Locking during
another request and replacing the connection under the same alias also kept
the new message blocked. Reopening either message made no automatic image request.
The test reports a skip when sandboxed WebEngine is unavailable.

The return-visit check uses the same ID in two accounts. After approval,
locking and reopening the first message displays the saved image under a
fresh URL. The second account stays blocked. Returning to the first shows
the image again with no additional image request. The Rust tests exercise
cache eviction, document replacement, pixel protection and connection changes.

On Linux offscreen, the activity icon occupies a 36 px hover area after the
title in the 56 px toolbar. A delayed image response keeps the title in place.
Hovering shows **Downloading images…**. The Omarchy Inbox (1440 × 1024)
and List (800 × 1000) comparisons use Tokyo Night and synthetic sync pages.
The list shows the viewed row as read while the next arrival stays unread.
The connected toolbar keeps its own search and sync controls.

The `liveMailbox` regression in `47743a0` holds the account status response
while the reader opens Privacy and the user changes **Block remote images**.
The reader queues the reload and uses the current policy when the provider
becomes available. The test checks that the automatic request is distinct
from **Show once** and that re-enabling blocking removes the image.

The offscreen Linux comparison used Html-Dark and Prefs-Privacy at 1100 × 800
in the Mac dark palette. The connected reader keeps the message list and
shows a white HTML sheet with a separate blocked-image notice. The reference
shows an approved landscape in a full-width reader. The Privacy switches align
at the leading edge of the 380 px control column. The preview uses explanatory
text in place of trusted sender counts and has separate lock triggers.
Native Wayland and packaged helper verification remain open.

## Synthetic reader latency on Linux

On 29 December 2026, five fresh test processes ran the same sequence on Omarchy
4.6.3 x86-64 with Qt 6.12.1, offscreen software rendering and sandboxed WebEngine.
A temporary instrumented copy of `liveMailbox` at `8caa46c` used a shell provider
that delayed the initial text and HTML responses by 250 ms each. It returned the
same cached HTML on subsequent reads. A synthetic sync refreshed the header.
The final read disabled the fixture's uncached path.

| Action | Median first progress frame | Median visible body | Body range |
| --- | ---: | ---: | ---: |
| Open uncached plain text | 9 ms | 280 ms | 273–294 ms |
| Check for HTML… before sync | 11 ms | 728 ms | 659–779 ms |
| Reopen cached HTML before sync | 11 ms | 123 ms | 88–176 ms |
| Reopen after sync | 16 ms | 116 ms | 101–128 ms |
| Reopen offline | 10 ms | 118 ms | 81–136 ms |

Each timer started at Return or Space. Feedback used the first `frameSwapped`
with `liveProgress` visible. The body check sampled at 5 ms intervals, grabbing
the window once the text item was populated and visible or looking for the
HTML heading's distinctive background color. During the HTML check the existing
text remained available. The table measures when the formatted version appeared.

HTML appeared before sync in all five runs. The first HTML display includes
WebEngine startup. These observations include test and capture overhead and
exclude actual provider sessions, encrypted storage and sync contention.
The reported delay still needs controlled measurements with those costs separated.

## Encrypted reader timing on Linux

On 29 December 2026 the [release probe](../crates/providers/live/src/latency.rs)
ran on Omarchy x86-64 with an Intel Core i5-1145G7. It reopened a temporary
SQLCipher profile 30 times per condition. Each connection checked the account
generation and read the same 8 KiB synthetic body twice. During the second
series another connection committed 31 batches of 50 synthetic headers,
waiting 25 ms between pulls. The writer used the same scheduling priority as
the reader to exercise contention.

| Stage | Idle median | Idle p95 | During sync median | During sync p95 |
| --- | ---: | ---: | ---: | ---: |
| Reader lock, encrypted open and schema setup | 249 ms | 263 ms | 258 ms | 365 ms |
| First cached body lookup | 142 µs | 220 µs | 133 µs | 309 µs |
| Repeat lookup on the same connection | 29 µs | 63 µs | 28 µs | 57 µs |

Run from the repository root with other builds stopped.

```sh
cargo test --locked --release -p plunder-live latency::encrypted_reader -- --ignored --show-output
```

These are fresh database connections with a warm filesystem cache. They exclude
the OS keyring, provider authentication, network, serialization and rendering.
A separate 30-run launch check timed `build/plunderd --help` through process
exit with stdout discarded. The median was 5.1 ms and p95 was 6.7 ms while
other tests were running. This isolates executable launch and exit from
profile access and provider session setup. The desktop timings above use a
different fixture and should be kept separate.

Encrypted open alone exceeded the [proposed 100 ms cached thread goal](../PLAN.md#initial-engineering-budgets).
The [reader worker](../crates/providers/live/src/reader.rs) in `34230b6`
now keeps one encrypted connection between requests. It checks the database
file identity before and after each request, validates the generation before
opening a message and releases its operation lock before writing the reply.
A malformed request, stale identity or provider error ends the worker.

A second run on the same machine measured 30 requests per condition with a
warm reader. The writer committed 32 batches. The repeated response includes
locking, file checks, generation verification, the cached body and related
metadata, and JSON serialization. The fresh-open comparison measures the
cost avoided on each subsequent request.

| Stage | Idle median | Idle p95 | During sync median | During sync p95 |
| --- | ---: | ---: | ---: | ---: |
| Fresh lock and encrypted open | 219 ms | 363 ms | 256 ms | 266 ms |
| Reused reader response | 0.29 ms | 0.47 ms | 0.55 ms | 0.76 ms |

The first request still opens the profile. The warm timings exclude pipe
transfer, Qt parsing and rendering. Repeat with a large seeded account and
measure input through visible content before judging the desktop latency goal.

The [Qt test](../tests/ui.cpp) `persistentReader` uses a synthetic line-oriented
provider. It verifies that listing and opening use the same worker, locking
closes the pipe, and unlocking starts a new worker. It also checks split
replies, byte progress, cancellation and recovery after a truncated reply.
The Rust tests use two connections to a disposable SQLCipher profile. They
verify updates from another writer, simultaneous sync, stale generations,
file replacement, bounded input and lock release between requests.

## Reader refresh and scrolling on Linux

On Omarchy 4.6.3 x86-64 with Qt 6.12.1, `liveMailboxImageIsolation`
(`a77287d`) kept the same WebEngine view, private URL and visible fixture
image during scheduled sync. The selected row moved when another account
with the same message ID changed position. The final header refresh restored
the original order without another image request. This sequence did not
reproduce the intermittent loss of **Show once** images.

In `liveMailbox`, a Linux swipe ending without momentum stopped abruptly
before `a65131a`. The [reader](../apps/desktop/qml/Newsletter.qml) now
lets Qt coast after a fast phased pixel swipe when the document fits the
WebEngine surface (up to 4096 logical pixels). A new swipe stops the motion.
The test also checks native momentum, ordinary wheel input and scrolling in
a taller document. The fallback leaves taller documents to WebEngine.
A separate exploratory sequence that switched from momentum within a tall
document to a reverse wheel event left the page 120 px down. Verify the
boundary in both directions on physical Wayland and Mac trackpads.

Three completed release runs used a temporary CMake installation, an empty
working directory, isolated home and runtime directories, and offscreen
software rendering. The installed desktop linked system Qt WebEngine Quick.
The Qt test executable copied beside the installed programs launched
`/usr/lib/qt6/QtWebEngineProcess` with no sandbox override. All three focused
tests ran without skips. This checks system Qt discovery on the development
machine. Clean-install acceptance with the packaged app remains open.

The [Html-Dark](../design/wireframes/Html-Dark.html) comparison used 1100 × 800
in the Mac dark palette on Linux. The connected view retained its list and
the white sheet with 24 px padding. The fixture showed blocked images, then
one approved solid-color image with the remaining images blocked. The
reference shows sender approval and an illustrated banner.

## Encrypted reader frames on macOS

On 29 December 2026, the release build on Apple Silicon (macOS 27.2.1,
Qt 6.12.1 Cocoa, basic render loop, 1440 × 963 at 1×) opened a synthetic
SQLCipher inbox with 100,000 headers plus one message in a second account.
The [Qt probe](../tests/ui.cpp) times Return and J through the first swapped
frame with the activity icon or requested body, then through the first frame
with that body's unique text. The [Rust fixture](../crates/providers/live/src/latency.rs)
uses the desktop pipe and production reads with a test key. A separate process
committed ten batches of 50 headers during the loaded run.

| Cached plain text (about 8 KiB) | First feedback | Body visible |
| --- | ---: | ---: |
| First open after loading headers | 1.9 ms | 35.1 ms |
| Warm, idle (20 reads, median / p95) | 17.7 / 20.8 ms | 18.6 / 46.7 ms |
| Warm, syncing (20 reads, median / p95) | 18.5 / 22.0 ms | 21.4 / 26.3 ms |
| First after one minute idle | 31.0 ms | 155.7 ms |
| First after another minute idle, syncing | 22.5 ms | 127.3 ms |

Both timeouts closed the pipe and the next read started a new worker. The
read immediately after the first restart took 17.9 ms. The two cold values
are single observations. Other development processes were active. The probe
includes Qt layout and frame submission, excludes physical display latency,
and does not exercise keyring access, HTML or network downloads.

Run from the repository root with the desktop session active. Allow just
over two minutes and keep the test window active throughout.

```sh
bin/build
probe=$(cargo test --locked --release -p plunder-live --lib --no-run --message-format=json |
  node -e 'for (const line of require("fs").readFileSync(0,"utf8").trim().split("\n")) {
    const item = JSON.parse(line)
    if (item.target?.name === "plunder_live" && item.executable) console.log(item.executable)
  }')
test -x "$probe" && PLUNDER_READER_PROBE="$probe" QSG_RENDER_LOOP=basic \
  QT_QUICK_CONTROLS_STYLE=Basic build/plunder_tests persistentReader
```

Each timing line gives feedback and content in microseconds, in that order.

## Reader interaction checks on Apple Silicon

On macOS 27.2.1 with Qt 6.12.1, pressing Return on the selected message
after **Show once** started another read, tearing down the approved document.
In `57cf0f0`, reactivating that account, generation and message preserves the
view and URL. The synthetic image stayed visible across reordering and final
refresh. Changing the privacy policy still reloads the document. The test
also exercises lock, cancellation and another account with the same ID.
This reproduces one reload path. The [later page displacement test](#keeping-the-open-message-across-pages) reproduced a separate loss without input.

The long HTML fixture was 5748 logical pixels high in the offscreen run.
A synthetic gesture that started above the 4096 px WebEngine limit moved
the outer reader, then left the inner position at zero despite two additional
momentum events. In `0a421ed` the reader forwards pixel deltas across the
boundary as ordinary wheel events when it took the start of the gesture.
The test checks movement inside the page, another wheel step and the return
to the top. It passed three consecutive Cocoa runs. Physical momentum,
reverse swipes and Linux devices that emit no momentum on long pages still
need verification.

Compared the Cocoa capture with [Html-Dark](../design/wireframes/Html-Dark.html)
at 1100 × 800 in Mac dark. Both use a white sheet inset by 24 px with the
permission notice outside. The connected reader retains the 360 px list,
uses a solid fixture image and says **Some images blocked**. The full-width
reference shows a landscape with sender approval. Keyboard checks covered
Return, Space, J/K and Escape, including a return to the list at 800 × 1000.

## Staged WebEngine on Apple Silicon

On 29 December 2026 the first Homebrew deployment left eight absolute Qt
library paths in the nested WebEngine helper. The two SVG plugins also
reported an unresolved QtSvg search path. [bin/test-mac-reader](../bin/test-mac-reader)
makes QtSvg available during deployment and relocates the helper's Qt
dependencies to the bundled frameworks. It preserves the helper entitlements
when signing the test copy and checks the signature and executable links.

On macOS 27.2.1 arm64 with Qt 6.12.1 and Homebrew qtwebengine 6.140.1,
the fresh stage passed both Cocoa tests with no skips. The tests used an
empty working directory, a temporary home, the bundled helper selected
explicitly and no sandbox override. The earlier manual stage also passed
with automatic helper discovery. The test bundle includes QtTest and the
fixture executables. Verify a distributable app separately on a clean Mac
without Homebrew, including helper discovery, signing and notarization.

## Keeping the open message across pages

In the synthetic regression, 50 newer headers pushed the open message from
the first page to the second. Before `ea88930`, an intermediate sync page
cleared the approved HTML without any reader input. Now the reader keeps
its page during displacement. The final refresh resolves the account,
generation and message ID in the filtered mailbox and counts the rows ahead
of it using the same date, account and ID ordering as the list. Explicit
paging and filtering still use the requested offset. A missing, replaced
or filtered-out message cannot direct the refresh to a different page.

The Qt test checks that the WebEngine view, private URL and approved image
survive displacement and the final refresh without a second image request.
Removing the message while another account retains the same ID revokes both
the document and image URLs. This reproduces one cause of disappearing
images. Verify other reports separately if the message stays on its page.

On macOS 27.2.1 arm64 and Fedora 45 aarch64, Qt 6.12.1 offscreen tests passed
with WebEngine required and sandboxing enabled. The Fedora run used a
non-root user in Podman, a temporary home and CMake-installed programs with
the test executable beside them. Both reader tests, progressive sync and
automatic tray sync passed. The container lacked a system bus and GPU context.
A native Cocoa retry could not activate the test windows.

Compared [Html-Dark](../design/wireframes/Html-Dark.html) at 1100 × 800 in
Mac dark on both systems. The connected view retains the 360 px list,
external notice and white sheet with 24 px padding. It shows a solid image
and partial approval where the full-width reference shows a landscape.
Fedora used a fallback font for the heading. On the Mac, the Tokyo Night
[Omarchy-List](../design/wireframes/Omarchy-List.html) comparison at 800 × 1000
showed focus on the same message after Escape during sync. The connected
toolbar has a separate search row and header-only rows omit previews.

## Unified inbox refresh timing

The [release probe](../crates/providers/live/src/latency.rs) opens a disposable
encrypted profile with 100,000 headers and one message in a second account.
It requests an open message on the second page from an initial offset of
zero. It verifies the returned row and page on each request. Run with

```sh
cargo test --locked --release -p plunder-live latency::unified_refresh -- --ignored --show-output
```

On macOS 27.2.1 arm64, ten reads per condition gave the following Rust
timings. Each sync batch inserted 50 synthetic headers. The probe allowed
25 ms between requests. The new index in `d3f2c15` follows the unified
date, account and ID ordering. Reopening the older profile created the
index and grew its database file by 2,019,328 bytes.

| Refresh | Original median / p95 | Indexed median / p95 |
| --- | ---: | ---: |
| Idle | 289.6 / 291.3 ms | 47.9 / 48.2 ms |
| During sync | 366.7 / 403.6 ms | 48.4 / 54.1 ms |

Both runs used the cursor-based fixture after `14f80c9`. Gmail and JMAP
skip the prior scan of all local flags. IMAP still needs those flags to
identify changed messages. These measurements exclude Qt rendering, keyring
access and network requests. The p95 here is the slowest of ten samples.

## Encrypted reader frames on Fedora ARM64

The [same 100,000-header probe](#encrypted-reader-frames-on-macos) ran on
Fedora 45 aarch64 in Podman with six virtual CPUs and 6 GiB of memory.
Qt 6.12.1 used the offscreen platform at 1440 × 1024 and 1× scale, the
software backend and the basic render loop. The writer committed 16 pages.

| Cached plain text | First feedback | Body frame |
| --- | ---: | ---: |
| First open after loading headers | 3.7 ms | 19.4 ms |
| Warm, idle (20 reads, median / p95) | 15.9 / 17.8 ms | 16.2 / 19.0 ms |
| Warm, syncing (20 reads, median / p95) | 16.9 / 17.8 ms | 16.9 / 17.8 ms |
| First after one minute idle | 38.3 ms | 90.5 ms |
| First after another minute idle, syncing | 14.3 ms | 65.1 ms |

Both idle timeouts retired the worker. Each restart row is a single
observation. The next read after the first restart took 46.1 ms to submit
the body frame. These virtualized software timings exclude Wayland
presentation, physical display latency, keyring access and network misses.

## Uncached IMAP body frames on Apple Silicon

In `77eb07e`, the [encrypted reader probe](#encrypted-reader-frames-on-macos)
can start without cached parts. On macOS 27.2.1 arm64, Qt 6.12.1 offscreen
with software rendering, the basic loop and the light theme, the reader
opened a different synthetic 8 KiB plain-text message on each request.
A fresh loopback TCP connection handled login, EXAMINE, BODYSTRUCTURE and
BODY.PEEK. The fixture held the body for 250 ms before replying. The test
uses the production IMAP parser, encrypted cache and desktop pipe. It
bypasses credential lookup, TLS, provider authentication and the public
network. No provider account is required.

| Cache miss | First feedback | Body frame |
| --- | ---: | ---: |
| First after loading headers | 18.6 ms | 307.6 ms |
| Warm worker, idle (20 reads, median / p95) | 8.4 / 11.7 ms | 313.1 / 318.6 ms |
| Warm worker, syncing (20 reads, median / p95) | 4.6 / 5.8 ms | 281.9 / 284.2 ms |
| First after one minute idle | 22.7 ms | 402.7 ms |
| First after another minute idle, syncing | 8.0 ms | 385.8 ms |

Every miss submitted a progress frame before the content frame. The
writer committed 178 pages. The two phases ran sequentially on a shared
development machine. The difference between them does not establish a
speedup from sync. Each restart is a single observation. Physical display
latency and real network stalls remain unmeasured.

Use the build and probe selection commands from the Mac section above, then run

```sh
PLUNDER_READER_PROBE="$probe" PLUNDER_READER_MISSES=1 PLUNDER_THEME=light \
  QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software QSG_RENDER_LOOP=basic \
  QT_QUICK_CONTROLS_STYLE=Basic PLUNDER_REQUIRE_WEBENGINE=1 build/plunder_tests persistentReader
cargo test --locked -p plunder-live latency::imap_miss_then_cached_read -- --ignored
```

The second test reopens the same message and fails if it connects again.

## Switching cached HTML on Linux

The connected reader reuses its WebEngineView when changing HTML messages
and when **Show once** supplies a replacement document. Each document still
gets a new private origin. Changing messages revokes earlier URLs, stops any
outstanding load and hides the old page. Only the current URL can signal
success or failure. A successful load clears navigation history. Closing
the reader, locking and plain-text-only responses release the view.

The [Qt test](../tests/ui.cpp) switches between two synthetic accounts
with matching message IDs. One message has an approved image and the other
blocks images. The test checks view identity, image visibility, revocation
of old page and image URLs, and removal of the view on lock and deletion.
Keep the distinct origins. A trial using subdomains of one site showed
the earlier image after the next document reported a successful load.

After `bin/build`, run the optional timing loop with sandboxed WebEngine.

```sh
QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software PLUNDER_THEME=light \
  PLUNDER_REQUIRE_WEBENGINE=1 PLUNDER_HTML_PROBE=1 \
  build/plunder_tests liveMailboxImageIsolation
```

On Omarchy 4.6.3 x86-64 with Qt 6.12.1, each process timed 20 returns
from the blocked message with J and K. Timing starts at K and ends when
a window capture contains the approved raster. The loop waits 5 ms between
captures. It includes the shell fixture, QML and software rendering.
It excludes network, keyring, encrypted storage and physical presentation.
For comparison, the same test harness loaded the QML resources from
`6000355` and from this change in separate processes. The old version ran
without assertions requiring view reuse. Each row pools two runs per version.

| 40 switches per version, 30 December 2026 | Recreate view, median / p95 | Reuse view, median / p95 |
| --- | ---: | ---: |
| No concurrent build | 117 / 158 ms | 105 / 132 ms |
| Concurrent desktop compilation | 162.5 / 192 ms | 127.5 / 147 ms |

The build ran with the old, new, new, old sequence. The idle run reversed
that order. These are small samples under variable machine load. Chromium
can still start another renderer process for a new origin. Reusing the
Qt view leaves navigation, document layout and painting on the display path.

The WebEngine-required release build passed all 89 desktop tests. Three
focused runs of `liveMailboxImageIsolation`, `liveMailbox` and `offlineReader`
also passed. The Linux offscreen comparison with Html-Dark at 1100 × 800
in the Mac dark palette kept the white sheet and 24 px inset. The connected
fixture retains the list pane and shows a solid test raster after approval.
Native Wayland, Cocoa and real account timings remain open.

## HTML transitions on Linux

On Omarchy x86-64 with Qt 6.12.1, offscreen captures while switching
synthetic messages in `liveMailboxImageIsolation` showed the dark pane,
then an empty white sheet for roughly 70 ms, then the formatted body.
The sheet changed height during layout. The reader now clears old content
immediately and fades just its empty background for 180 ms. The incoming
sheet and browser fade in together for 120 ms when the private URL matches
the completed load. Navigation stays available throughout. With the Qt
reduced-motion hint, the reader allows 32 ms for Chromium to paint and
reveals the document without animation. The reduced-motion branch was
checked with a forced value in a temporary build.

The fixture now checks that the outgoing raster disappears even at partial
opacity. The optional timing loop detects the first recognizable magenta
pixels and separately checks that the image reaches full opacity before
the next switch. The historical table above used fully opaque pixels.
For a message with both HTML and a local preview, the HTML viewport sets
the scrollable height. The settled blocked and approved captures matched
the previous Linux captures pixel for pixel at 1100 × 800 in the Mac dark
palette. Physical display timing and native system motion settings still
need checks on Wayland and Cocoa.
