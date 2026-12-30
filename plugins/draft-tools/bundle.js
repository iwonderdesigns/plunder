// Reviewed sample draft action. Substitute once so inserted text stays literal.
(input => {
  const { subject, recipient, body, file } = JSON.parse(input)
  const values = { subject, recipient, file }
  const issues = []
  if (!subject.trim()) issues.push('Add a subject')
  if (!recipient.trim()) issues.push('Add a recipient')
  const proposal = body.replace(/\{\{(subject|recipient|file)\}\}/g, (token, field) => {
    if (typeof values[field] === 'string') return values[field]
    if (!issues.includes('Select a text attachment')) issues.push('Select a text attachment')
    return token
  })
  if (!proposal.trim()) issues.push('Add a message')
  return JSON.stringify({ body: proposal, issues })
})
