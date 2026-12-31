export type Mailbox = "Inbox" | "Drafts" | "Sent" | "Archive"
export type Message = {
  id: number
  name: string
  subject: string
  time: string
  text: string
  box: Mailbox
  star: boolean
  unread: boolean
}

export const sample: Message[] = (
  [
    [
      "Maya Chen",
      "Winter field notes",
      "10:42 AM",
      "Hi Alex,\n\nThe first proofs are in. I tried a quieter cover this time, with a little more room for the landscape.\n\nWhat do you think of the crop? If it feels right, I’ll send it to print this afternoon.\n\nMaya",
    ],
    [
      "Daniel Park",
      "January schedule",
      "10:18 AM",
      "Here’s the latest draft of the January schedule. I moved our planning session to Monday so we have the rest of the week for fieldwork.",
    ],
    [
      "Linear",
      "Weekly digest",
      "9:50 AM",
      "Your team closed six issues this week. The new keyboard shortcuts are ready for review.",
    ],
    [
      "Nora Ellis",
      "Lunch tomorrow?",
      "9:23 AM",
      "Are you free for lunch around 12:30? There’s a new spot near the studio.",
    ],
    [
      "The Paris Review",
      "The winter issue",
      "8:30 AM",
      "The winter issue is here, with new fiction, essays and poetry.",
    ],
    [
      "Sam Rivera",
      "Contact sheets",
      "Yesterday",
      "I’ve picked out a few shots for the next issue. Want to go through them on Friday?",
    ],
    ["Alex Morgan", "Re: Studio keys", "Monday", "I’ll leave the spare key at the front desk.", "Sent"],
    ["Alex Morgan", "Travel plans", "Monday", "Here are my notes for the trip.", "Drafts"],
    ["Zoe Lin", "Happy holidays", "Dec 24", "Wishing you a restful break!", "Archive"],
  ] as const
).map(([name, subject, time, text, box], id) => ({
  id,
  name,
  subject,
  time,
  text,
  box: box ?? "Inbox",
  star: id === 3,
  unread: id < 3,
}))
