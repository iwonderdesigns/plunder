import type { Metadata } from "next"
import Link from "next/link"
import { Icon } from "./icons"
import { Header, InboxPreview } from "./preview"
import "./home.css"

export const metadata: Metadata = {
  title: "Plunder — Email, reclaimed.",
  description:
    "Explore Plunder, a keyboard-first desktop email client in development for Linux and macOS. Try the sample inbox.",
}

export default function Home() {
  return (
    <div className="home">
      <Header />
      <main>
        <InboxPreview />
        <section id="features" className="block">
          <small>Features</small>
          <h2>Stay in the flow.</h2>
          <div className="grid">
            <div>
              <b>
                <Icon name="keyboard" />
              </b>
              <h3>Keep your hands on the keys</h3>Move through conversations with J and K. Star one with S.
              Archive it with E. Plunder also lets you remap shortcuts or start from Gmail or Vim presets.
            </div>
            <div>
              <b>
                <Icon name="square-terminal" />
              </b>
              <h3>Pick up in the terminal</h3>The desktop app and CLI talk to the same local service. Archive
              a thread in the terminal and it leaves your desktop inbox, too.
            </div>
            <div>
              <b>
                <Icon name="puzzle" />
              </b>
              <h3>Write your own tools</h3>Build and test plugins with the TypeScript SDK. The bundled
              Follow-ups example shows how to keep track of conversations that need another look.
            </div>
          </div>
        </section>
        <section id="security" className="block architecture" aria-labelledby="security-title">
          <div className="explain">
            <small>Architecture &amp; security</small>
            <h2 id="security-title">
              Two ways in.
              <br />
              One local server.
            </h2>
            <p>
              Archive a message in the terminal and it leaves your desktop inbox, too. Both clients ask{" "}
              <code>plunderd</code> to read and update the same mailbox.
            </p>
            <h3>Local connections</h3>
            <p>
              The client and server check that they run under the same OS user ID. This keeps other users out
              of the socket. Apps running as you can still connect.
            </p>
            <h3>Encrypted on disk</h3>
            <p>
              SQLCipher encrypts the account registry and each account’s mail database. By default, the server
              gets the profile key from macOS Keychain or Linux Secret Service.
            </p>
          </div>
          <figure className="system" aria-label="Plunder’s local architecture">
            <div className="boundary">On your computer</div>
            <div className="pair">
              <div className="node">
                <svg
                  aria-hidden="true"
                  className="lucide lucide-panels-top-left"
                  xmlns="http://www.w3.org/2000/svg"
                  width="24"
                  height="24"
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.65"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                >
                  <rect width="18" height="18" x="3" y="3" rx="2" />
                  <path d="M3 9h18" />
                  <path d="M9 21V9" />
                </svg>
                <strong>Desktop UI</strong>
                <span>Qt Quick</span>
              </div>
              <div className="node">
                <svg
                  aria-hidden="true"
                  className="lucide lucide-square-terminal"
                  xmlns="http://www.w3.org/2000/svg"
                  width="24"
                  height="24"
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.65"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                >
                  <path d="m7 11 2-2-2-2" />
                  <path d="M11 13h4" />
                  <rect width="18" height="18" x="3" y="3" rx="2" ry="2" />
                </svg>
                <strong>Mail CLI</strong>
                <code>plunder</code>
              </div>
            </div>
            <div className="wire">
              <svg aria-hidden="true" viewBox="0 0 100 80" preserveAspectRatio="none">
                <path d="M25 0V21H75V0M50 21V80" />
              </svg>
              <span>
                <svg
                  aria-hidden="true"
                  className="lucide lucide-shield-check"
                  xmlns="http://www.w3.org/2000/svg"
                  width="24"
                  height="24"
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.65"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                >
                  <path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z" />
                  <path d="m9 12 2 2 4-4" />
                </svg>
                Local Unix socket
              </span>
            </div>
            <div className="node daemon">
              <svg
                aria-hidden="true"
                className="lucide lucide-server"
                xmlns="http://www.w3.org/2000/svg"
                width="24"
                height="24"
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                strokeWidth="1.65"
                strokeLinecap="round"
                strokeLinejoin="round"
              >
                <rect width="20" height="8" x="2" y="2" rx="2" ry="2" />
                <rect width="20" height="8" x="2" y="14" rx="2" ry="2" />
                <line x1="6" x2="6.01" y1="6" y2="6" />
                <line x1="6" x2="6.01" y1="18" y2="18" />
              </svg>
              <strong>Local server</strong>
              <code>plunderd</code>
            </div>
            <div className="wire lower">
              <svg aria-hidden="true" viewBox="0 0 100 54" preserveAspectRatio="none">
                <path d="M25 54V27H75V54M50 27V0" />
              </svg>
            </div>
            <div className="pair protected">
              <div className="node">
                <svg
                  aria-hidden="true"
                  className="lucide lucide-database"
                  xmlns="http://www.w3.org/2000/svg"
                  width="24"
                  height="24"
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.65"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                >
                  <ellipse cx="12" cy="5" rx="9" ry="3" />
                  <path d="M3 5V19A9 3 0 0 0 21 19V5" />
                  <path d="M3 12A9 3 0 0 0 21 12" />
                </svg>
                <strong>Mail databases</strong>
                <span>
                  <svg
                    aria-hidden="true"
                    className="lucide lucide-lock-keyhole"
                    xmlns="http://www.w3.org/2000/svg"
                    width="24"
                    height="24"
                    viewBox="0 0 24 24"
                    fill="none"
                    stroke="currentColor"
                    strokeWidth="1.65"
                    strokeLinecap="round"
                    strokeLinejoin="round"
                  >
                    <circle cx="12" cy="16" r="1" />
                    <rect x="3" y="10" width="18" height="12" rx="2" />
                    <path d="M7 10V7a5 5 0 0 1 10 0v3" />
                  </svg>
                  SQLCipher
                </span>
              </div>
              <div className="node">
                <svg
                  aria-hidden="true"
                  className="lucide lucide-key-round"
                  xmlns="http://www.w3.org/2000/svg"
                  width="24"
                  height="24"
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.65"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                >
                  <path d="M2.586 17.414A2 2 0 0 0 2 18.828V21a1 1 0 0 0 1 1h3a1 1 0 0 0 1-1v-1a1 1 0 0 1 1-1h1a1 1 0 0 0 1-1v-1a1 1 0 0 1 1-1h.172a2 2 0 0 0 1.414-.586l.814-.814a6.5 6.5 0 1 0-4-4z" />
                  <circle cx="16.5" cy="7.5" r=".5" fill="currentColor" />
                </svg>
                <strong>OS key store</strong>
                <span>Profile key</span>
              </div>
            </div>
            <figcaption>Default preview setup · Sample mail only</figcaption>
          </figure>
          <details>
            <summary>What does local encryption protect?</summary>
            <p>
              Someone who copies the database files needs the profile key to read them. Once unlocked, the
              server can read mail even if you close the desktop window. Quit Plunder or run{" "}
              <code>plunder shutdown</code> to stop it.
            </p>
            <p>
              Local encryption doesn’t provide end-to-end encryption between correspondents. This demo uses
              fictional messages. The desktop alpha supports controlled test accounts and local drafts.
            </p>
          </details>
        </section>
        <section id="why" className="block split">
          <div>
            <small>A note from the maker</small>
            <h2>
              Why another
              <br /> email client?
            </h2>
          </div>
          <div className="letter">
            I wanted the same inbox on my Linux desktop and my Mac. One that felt at home in a tiled window on
            Omarchy and looked just as good with a long letter open on my Mac.
            <p>
              Most days I want to read, reply, and move on without reaching for the mouse. Some days I want to
              open a terminal and teach my inbox a new trick.
            </p>{" "}
            I built Plunder because I wanted both, and I wanted to know exactly where my mail was stored and
            who held the key.
          </div>
        </section>
      </main>
      <footer>
        <a className="logo" href="#top">
          <img src="/assets/mark.svg" alt="" />
          Plunder
        </a>
        <Link href="/docs">Docs</Link>
        <a href="#top">Back to top ↑</a>
      </footer>
    </div>
  )
}
