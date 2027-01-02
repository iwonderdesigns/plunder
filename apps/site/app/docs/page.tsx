import type { Metadata } from "next"
import Link from "next/link"
import "./guide.css"

export const metadata: Metadata = {
  title: "Plunder user guide · Desktop email for macOS and Linux",
  description: "Try Plunder with sample mail, learn the keyboard shortcuts, save local drafts and set up a test mailbox.",
}

export default function UserGuide() {
  return (
    <div className="guide">
      <a className="skip" href="#start">Skip to guide</a>
      <header>
        <Link className="brand" href="/" aria-label="Plunder home"><img src="/assets/mark.svg" alt="" width="42" height="40" />Plunder</Link>
        <nav aria-label="Quick links">
          <a href="#start">Get started</a>
          <a href="#keys">Shortcuts</a>
          <a href="#help">Troubleshooting</a>
        </nav>
        <span className="status">In development</span>
      </header>
      <main>
        <div className="hero">
          <h1>Plunder <em>user guide</em><span>.</span></h1>
          <p>Take a tour of the inbox with fictional mail.<br />No account needed.</p>
          <a className="button" href="#tour">Try the inbox <span aria-hidden="true">↓</span></a>
        </div>
        <div className="book">
          <nav aria-label="Guide contents">
            <strong>In this guide</strong>
            <a href="#start">Get started</a>
            <a href="#tour">Try the inbox</a>
            <a href="#drafts">Save a draft</a>
            <a href="#keys">Keyboard shortcuts</a>
            <a href="#accounts">Add a test account</a>
            <a href="#offline">Sync and offline mail</a>
            <a href="#help">Troubleshooting</a>
          </nav>
          <article>
            <section id="start">
              <h2>Get started</h2>
              <p>Open Plunder on macOS or Linux. On your first launch, unlock macOS Keychain or Linux Secret Service if prompted. Plunder uses it to open your encrypted mailbox.</p>
              <p>With no accounts connected, you’ll see a sample inbox. You can read, archive and write messages here. Changes stay on this computer. Nothing gets sent.</p>
              <details>
                <summary>How do I run Plunder from source?</summary>
                <p>Install Git, CMake 3.24 or later, a C++17 compiler, stable Rust with Cargo, Node.js 24 or later and Qt 6.8 or later. See the <a href="https://github.com/iwonderdesigns/plunder#run-the-desktop-preview">platform instructions</a> for the required Qt modules and system packages.</p>
                <p>Run these commands in a terminal. The first build can take several minutes.</p>
                <pre><code>{"git clone https://github.com/iwonderdesigns/plunder.git\ncd plunder\nbin/run"}</code></pre>
              </details>
            </section>
            <section id="tour">
              <h2>Try the inbox</h2>
              <p>Already connected? Choose <b>Preferences → Accounts → View sample mail</b> for this session. You can switch back with <b>Return to connected mail</b>.</p>
              <ol>
                <li>In the inbox, press <kbd>J</kbd> to move down or <kbd>K</kbd> to move up. Select <i>Winter field notes</i> and press <kbd>Enter</kbd> to read it.</li>
                <li>Press <kbd>S</kbd> to toggle the star. Press it again to put the star back the way it was.</li>
                <li>Press <kbd>E</kbd> to archive the conversation. It disappears from the inbox. Press <kbd>⌘</kbd> <kbd>Z</kbd> on Mac or <kbd>Ctrl</kbd> <kbd>Z</kbd> on Linux to bring it back.</li>
                <li>Open search with <kbd>⌘</kbd> <kbd>K</kbd> or <kbd>Ctrl</kbd> <kbd>K</kbd>. Type <b>Winter</b> in Mail to find the conversation again. Press <kbd>Tab</kbd> to explore Commands and Go to.</li>
              </ol>
              <p>In a narrow window, the message takes the place of the list. Press <kbd>Esc</kbd> to return. To change where messages open, go to <b>Preferences → Appearance</b>.</p>
            </section>
            <section id="drafts">
              <h2>Save a draft</h2>
              <p>Choose <b>Reply</b> on a message, type a few words and choose <b>Save draft</b>. Open <b>Drafts</b> to continue writing. Drafts stay on this computer, including for read-only accounts.</p>
              <p>In releases that support sending, choose a writable account in <b>Preferences → Accounts</b>. Open <b>More → Set up sending</b>, confirm your address and choose <b>Enable sending</b>. You can undo a send during the countdown.</p>
              <p><b>Recovery copy saved</b> means Plunder has a local copy of your latest edits. After an unexpected restart, look in Drafts for a separate copy. If saving fails, keep the editor open until you can save again. Copy any unconfirmed text somewhere safe before quitting.</p>
            </section>
            <section id="keys">
              <h2>Keyboard shortcuts</h2>
              <p>These are the Plunder defaults. Press <kbd>?</kbd> in the inbox to see your current bindings. You can change them in <b>Preferences → Shortcuts</b>.</p>
              <table aria-label="Default inbox and draft shortcuts">
                <thead><tr><th>Action</th><th>macOS</th><th>Linux</th></tr></thead>
                <tbody>
                  <tr><th>Next / previous</th><td colSpan={2}><kbd>J</kbd> / <kbd>K</kbd></td></tr>
                  <tr><th>Open / back</th><td colSpan={2}><kbd>Enter</kbd> / <kbd>Esc</kbd></td></tr>
                  <tr><th>Star / archive</th><td colSpan={2}><kbd>S</kbd> / <kbd>E</kbd></td></tr>
                  <tr><th>Undo move</th><td>⌘ Z</td><td>Ctrl Z</td></tr>
                  <tr><th>Search</th><td>⌘ K</td><td>Ctrl K</td></tr>
                  <tr><th>New draft</th><td>⌘ N</td><td>Ctrl N</td></tr>
                  <tr><th>Reply</th><td>⌘ R</td><td>Ctrl R</td></tr>
                  <tr><th>Save draft</th><td>⌘ S</td><td>Ctrl S</td></tr>
                </tbody>
              </table>
            </section>
            <section id="accounts">
              <h2>Add a test account</h2>
              <p className="note">Use a dedicated test mailbox with fictional messages. Plunder is in alpha. With edit access, actions such as reading a message can change mail on the server.</p>
              <ol>
                <li>Review the <a href="https://github.com/iwonderdesigns/plunder/blob/main/docs/read-only-alpha.md">provider setup instructions</a> for Gmail, IMAP or JMAP.</li>
                <li>Choose <b>Preferences → Accounts → Add account</b>. Select your provider and enter a unique short name using letters, digits or hyphens.</li>
                <li>Choose <b>Read-only</b> before signing in to keep read status changes local. Choose <b>Read and edit</b> only if you want to test changes on the server.</li>
                <li>Finish signing in and close Preferences. The first messages appear as Plunder downloads their headers. With multiple accounts, you’ll start in <b>Unified inbox</b>.</li>
              </ol>
            </section>
            <section id="offline">
              <h2>Sync and offline mail</h2>
              <p>By default, Plunder looks back 90 days and checks for new mail about every five minutes while the desktop is unlocked and running. Select an account and choose <b>Sync</b> to check now.</p>
              <p>Seeing a subject in the list doesn’t guarantee you can read the message offline. Plunder automatically keeps new inbox bodies for seven days from receipt. Archiving or deleting a message clears its automatic copy. Attachments download on request.</p>
              <p>In <b>Preferences → Accounts</b>, open the account’s <b>More → Sync settings</b>. Adjust <b>Keep offline (days)</b> or enter <b>0</b> to download messages only when you open them. You can also change the schedule or choose manual checks.</p>
            </section>
            <section id="help">
              <h2>Troubleshooting</h2>
              <details><summary>Why can’t Plunder open my mailbox?</summary>
                <p>Unlock Keychain on macOS or Secret Service on Linux, then choose <b>Retry</b>. Keep the existing profile keys. Deleting a key can make your encrypted mail and drafts inaccessible.</p>
              </details>
              <details><summary>Why is a message missing from search?</summary>
                <p>Check the selected folder and clear the unread filter. In a connected mailbox, search checks the sender, subject and downloaded plain text in the current view. Try the sender’s name, press Return, then open the message while online to download its body.</p>
              </details>
              <details><summary>Why are edits unavailable during sync?</summary>
                <p>Wait for sync to finish or choose <b>Stop sync</b>. Plunder keeps the pages already saved and resumes on the next check. For a connected account, check whether you granted edit access.</p>
              </details>
              <details><summary>How do I stop Plunder completely?</summary>
                <p>Save open drafts and choose <b>Quit Plunder</b>. Closing a window leaves the local mail service running. Quitting stops the service and pauses checks until you reopen Plunder.</p>
              </details>
            </section>
            <footer><a href="#top">Back to top ↑</a><a href="https://github.com/iwonderdesigns/plunder">Plunder on GitHub ↗</a></footer>
          </article>
        </div>
      </main>
    </div>
  )
}
