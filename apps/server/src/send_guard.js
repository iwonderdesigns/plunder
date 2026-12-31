;(input => {
  const subject = JSON.parse(input)
  if (typeof subject !== 'string') throw Error('Invalid subject')
  const { emit } = activateReviewed({ enabled: true })
  const result = emit('beforeSend', { subject })
  if (result === undefined) return 'allow'
  if (result && typeof result === 'object' && !Array.isArray(result) &&
      Object.keys(result).length === 1 && Object.hasOwn(result, 'cancel') &&
      typeof result.cancel === 'string' && result.cancel.trim()) return 'cancel'
  throw Error('Invalid decision')
})
