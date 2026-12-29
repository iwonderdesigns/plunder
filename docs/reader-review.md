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

## Connected mail

The connected reader uses a separate path from the sample newsletter. Gmail, JMAP and IMAP
look for an HTML body on demand. The encrypted provider database stores a sanitized fragment
alongside the original plain alternative or text extracted from HTML. Search and replies
continue to use text. Reopening cached mail does not require a network request.
**Check for HTML…** below the sender requests the HTML part directly when no sanitized HTML is cached.
Missing plain parts do not block this request. The existing text and attachment numbering survive the check.
The connected reader shows transient results in one dismissible toast above the reply controls.
Repeated notices share a count and the queue holds up to two additional notices.
Errors take priority over confirmations. The toast yields to a time-limited Undo action.

The [Rust reader](../crates/mail/src/reader.rs) rebuilds headings, paragraphs, lists, tables,
quotes and simple inline formatting. It accepts a small set of colors, sizes, alignment,
weight and spacing declarations. It drops active content and resource URLs, preserves link
text and substitutes image descriptions when present. The HTML path accepts UTF-8 input
up to 1 MiB, with limits on depth, node count and output size. Unsupported alternatives
leave plain text available.

The [desktop adapter](../apps/desktop/platform/mailrenderer.cpp) serves the current document
through an opaque URL on a dedicated off-the-record WebEngine profile. The profile blocks
all requests except main-frame reads of the private scheme. The handler checks the exact
current URL. The [view](../apps/desktop/web/MailWebView.qml) disables scripts, plugins,
images, local file access and external navigation. Builds without WebEngine retain the
structured newsletter and plain-text paths.

The synthetic liveMailbox test checks the Mac dark reader at 1100 × 800 against Html-Dark,
including visible content, switching to plain text and back using Space, and fallback when
a deliberate loopback navigation bypasses the view check. The listener received zero
connections on Apple Silicon. The connected reader keeps its list pane. The wireframe's
approved remote photo is omitted and the notice says images are blocked. Native Linux
rendering and packaged helper deployment remain unverified.
