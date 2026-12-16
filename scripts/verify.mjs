import concurrently from 'concurrently'

const commands = [
  { name: 'rust', command: 'pnpm run verify:backend && pnpm run verify:desktop' },
  { name: 'dashboard', command: 'pnpm run verify:dashboard' },
]

// concurrently forwards signals to both process trees but treats SIGINT as success.
let interrupted
process.once('SIGINT', () => {
  interrupted ??= 130
})
process.once('SIGTERM', () => {
  interrupted ??= 143
})

try {
  const events = await concurrently(commands, { prefix: 'name' }).result
  if (events.length !== commands.length || events.some(event => event.killed)) process.exitCode = 1
} catch (error) {
  // A failed command rejects with its already logged close events.
  if (!Array.isArray(error)) throw error
  process.exitCode = 1
} finally {
  if (interrupted) process.exitCode = interrupted
}
