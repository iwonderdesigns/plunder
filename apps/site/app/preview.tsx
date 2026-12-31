"use client"

import Link from "next/link"
import { useRef, useState, type KeyboardEvent } from "react"
import { Icon } from "./icons"
import { sample, type Mailbox, type Message } from "./sample"

export function Header() {
  const [menu, setMenu] = useState(false)
  const toggle = useRef<HTMLButtonElement>(null)
  return (
    <header
      onKeyDown={(event) => {
        if (event.key === "Escape" && menu) {
          setMenu(false)
          toggle.current?.focus()
        }
      }}
    >
      <a className="logo" href="#top">
        <img src="/assets/mark.svg" alt="" />
        Plunder
      </a>
      <button
        ref={toggle}
        id="toggle"
        aria-label="Menu"
        aria-controls="navigation"
        aria-expanded={menu}
        onClick={() => setMenu(!menu)}
      >
        <Icon name="menu" />
      </button>
      <nav id="navigation" aria-label="Main" className={menu ? "open" : ""} onClick={() => setMenu(false)}>
        <a href="#inbox">Preview</a>
        <a href="#features">Features</a>
        <a href="#security">Security</a>
        <a href="#why">Why Plunder?</a>
        <Link href="/docs">Docs</Link>
      </nav>
      <span className="status">In development</span>
    </header>
  )
}

const folders = [
  ["Inbox", "inbox"],
  ["Starred", "star"],
  ["Drafts", "file-text"],
  ["Sent", "send"],
  ["Archive", "archive"],
] as const
type Folder = (typeof folders)[number][0]
const shortcuts = [
  ["Move down / up", "J / K"],
  ["Open", "Enter"],
  ["Back", "Esc"],
  ["Star", "S"],
  ["Archive", "E"],
  ["Undo move", "Ctrl / ⌘ Z"],
  ["Search", "Ctrl / ⌘ K"],
  ["Help", "?"],
]

export function InboxPreview() {
  const app = useRef<HTMLDivElement>(null)
  const search = useRef<HTMLInputElement>(null)
  const help = useRef<HTMLDialogElement>(null)
  const composer = useRef<HTMLDialogElement>(null)
  const [mail, setMail] = useState(sample)
  const [folder, setFolder] = useState<Folder>("Inbox")
  const [query, setQuery] = useState("")
  const [selected, setSelected] = useState<number | null>(null)
  const [reading, setReading] = useState(false)
  const [last, setLast] = useState<{ id: number; box: Mailbox } | null>(null)

  function rows(f: Folder) {
    return mail.filter((m) => (f === "Starred" ? m.star : m.box === f))
  }
  const visible = rows(folder).filter((m) =>
    [m.name, m.subject, m.text].join(" ").toLowerCase().includes(query.toLowerCase()),
  )
  const current = visible.find((m) => m.id === selected) ?? visible[0]
  const canArchive = current && current.box !== "Archive"

  function choose(f: Folder) {
    setFolder(f)
    setQuery("")
    setSelected(null)
    setReading(false)
  }
  function update(id: number, changes: Partial<Message>) {
    setMail((messages) => messages.map((m) => (m.id === id ? { ...m, ...changes } : m)))
  }
  function open(id: number) {
    setSelected(id)
    update(id, { unread: false })
    setReading(true)
    app.current?.focus({ preventScroll: true })
  }
  function star() {
    if (current) update(current.id, { star: !current.star })
  }
  function archive() {
    if (!canArchive) return
    app.current?.focus({ preventScroll: true })
    setLast({ id: current.id, box: current.box })
    update(current.id, { box: "Archive" })
    if (folder !== "Starred") setSelected(null)
  }
  function undo() {
    if (!last) return
    update(last.id, { box: last.box })
    choose(last.box)
    open(last.id)
    setLast(null)
  }
  function keyboard(e: KeyboardEvent<HTMLDivElement>) {
    const k = e.key.toLowerCase()
    if (e.ctrlKey || e.metaKey) {
      if (k === "z" && e.target !== search.current) undo()
      else if (k === "k") search.current?.focus()
      else return
      e.preventDefault()
      return
    }
    if (k === "escape") {
      setReading(false)
      app.current?.focus()
      return
    }
    if (e.target === search.current || e.altKey) return
    if (k === "j" || k === "k") {
      const next = visible[visible.indexOf(current) + (k === "j" ? 1 : -1)]
      if (next) {
        open(next.id)
        requestAnimationFrame(() =>
          app.current?.querySelector(".selected")?.scrollIntoView({ block: "nearest" }),
        )
      }
    }
    if (k === "enter" && e.target === app.current && current) open(current.id)
    if (k === "s" && !e.repeat) star()
    if (k === "e" && !e.repeat) archive()
    if (k === "?") help.current?.showModal()
  }

  return (
    <>
      <div className="hero">
        <div className="sea" />
        <h1>
          Email, <i>reclaimed</i>
          <span>.</span>
        </h1>
        <p>
          A keyboard-first email client for Linux and macOS.
          <br />
          Beautiful to read. Fast to use. Private by design.
        </p>
        <div className="actions">
          <a
            className="primary"
            href="#inbox"
            onClick={() => requestAnimationFrame(() => app.current?.focus({ preventScroll: true }))}
          >
            Try the inbox <Icon name="arrow-down" />
          </a>
          <button className="keys" onClick={() => help.current?.showModal()}>
            <Icon name="keyboard" /> Shortcuts
          </button>
        </div>
      </div>
      <section id="inbox" aria-label="Interactive inbox preview">
        <div
          id="app"
          ref={app}
          tabIndex={0}
          onKeyDown={keyboard}
          className={reading && current ? "reading" : ""}
        >
          <aside>
            <div className="lights">
              <i />
              <i />
              <i />
            </div>
            <button id="compose" onClick={() => composer.current?.showModal()}>
              <Icon name="pencil-line" />
              Compose
            </button>
            <div id="folders">
              {folders.map(([f, icon]) => (
                <button
                  key={f}
                  className={folder === f ? "folder active" : "folder"}
                  aria-pressed={folder === f}
                  onClick={() => choose(f)}
                >
                  <Icon name={icon} />
                  {f}
                  <span>{rows(f).length}</span>
                </button>
              ))}
            </div>
            <small>Accounts</small>
            <div className="account">Work</div>
            <div className="account">Personal</div>
          </aside>
          <div className="middle">
            <div className="bar">
              <strong id="title">{folder}</strong>
              <label>
                <Icon name="search" />
                <input
                  ref={search}
                  type="search"
                  placeholder="Search"
                  aria-label="Search messages"
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                />
              </label>
            </div>
            <div id="list">
              {visible.map((m) => (
                <button
                  key={m.id}
                  className={["row", m === current ? "selected" : "", m.unread ? "unread" : ""].join(" ")}
                  aria-pressed={m === current}
                  onClick={() => open(m.id)}
                >
                  <time>{m.time}</time>
                  <strong>
                    {m.star ? "★ " : ""}
                    {m.name}
                  </strong>
                  <em>{m.subject}</em>
                  <span>{m.text}</span>
                </button>
              ))}
              {!current && <div className="empty">No messages found</div>}
            </div>
          </div>
          <div className="reader" key={current?.id}>
            <div className="bar">
              <button
                id="back"
                aria-label="Back"
                onClick={() => {
                  setReading(false)
                  app.current?.focus()
                }}
              >
                <Icon name="arrow-left" />
              </button>
              <button
                id="archive"
                title="Archive (E)"
                aria-label="Archive"
                disabled={!canArchive}
                onClick={archive}
              >
                <Icon name="archive" />
              </button>
              <button
                id="star"
                className={current?.star ? "starred" : ""}
                title="Star (S)"
                aria-label="Star"
                aria-pressed={!!current?.star}
                disabled={!current}
                onClick={star}
              >
                <Icon name="star" />
              </button>
              <button id="undo" title="Undo move" aria-label="Undo move" disabled={!last} onClick={undo}>
                <Icon name="undo-2" />
              </button>
              <button className="keys" aria-label="Shortcuts" onClick={() => help.current?.showModal()}>
                <Icon name="keyboard" />
              </button>
            </div>
            {current && (
              <article>
                <h3>{current.subject}</h3>
                <div className="sender">
                  <div className="avatar">
                    {current.name
                      .split(" ")
                      .map((w) => w[0])
                      .join("")}
                  </div>
                  <div>
                    <strong>{current.name}</strong>
                    <span>
                      {current.box === "Drafts"
                        ? "Local draft"
                        : current.box === "Sent"
                          ? "To Nora"
                          : "To me"}
                    </span>
                  </div>
                  <time>{current.time}</time>
                </div>
                <div>{current.text}</div>
              </article>
            )}
          </div>
        </div>
        <div className="caption">
          Interactive preview · Fictional mail{" "}
          <button
            id="reset"
            onClick={() => {
              setMail(sample)
              setLast(null)
              choose("Inbox")
            }}
          >
            Reset demo
          </button>
        </div>
      </section>
      <dialog ref={help} aria-labelledby="shortcuts">
        <form method="dialog">
          <button aria-label="Close">
            <Icon name="x" />
          </button>
        </form>
        <h2 id="shortcuts">Shortcuts</h2>Click inside the demo to use these keys.
        {shortcuts.map(([label, key]) => (
          <p key={label}>
            {label}
            <kbd>{key}</kbd>
          </p>
        ))}
      </dialog>
      <dialog ref={composer} aria-labelledby="draft-title">
        <form method="dialog">
          <button aria-label="Close">
            <Icon name="x" />
          </button>
        </form>
        <h3 id="draft-title">Demo draft</h3>
        <p>Stays in this preview until you reset it or leave the page.</p>
        <form
          method="dialog"
          onSubmit={(event) => {
            const data = new FormData(event.currentTarget)
            const draft: Message = {
              id: mail.length,
              name: "Alex Morgan",
              subject: String(data.get("subject") || "(No subject)"),
              text: String(data.get("message")),
              time: "Now",
              box: "Drafts",
              star: false,
              unread: false,
            }
            setMail([draft, ...mail])
            choose("Drafts")
            event.currentTarget.reset()
          }}
        >
          <input aria-label="Subject" name="subject" placeholder="Subject" />
          <textarea aria-label="Message" name="message" placeholder="Write a message" />
          <button id="save">Save draft</button>
        </form>
      </dialog>
    </>
  )
}
