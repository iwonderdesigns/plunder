import type { NextConfig } from "next"

const config: NextConfig = {
  // Keep the repository's agent instructions under version control.
  agentRules: false,
  experimental: { agentUpgrade: false },
  devIndicators: false,
}

export default config
