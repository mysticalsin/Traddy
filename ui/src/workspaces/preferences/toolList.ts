/** What an agent's settings need to start the tools. `program` is the whole path, because no installer puts Traddy on the PATH. */
export const entry = (program: string) => `{
  "mcpServers": {
    "traddy": {
      "command": ${JSON.stringify(program)},
      "args": ["mcp"]
    }
  }
}`;

/** The tools of `traddy mcp`, in its order. A test compares the names with crates/server/src/tools.rs. */
export const TOOLS: ReadonlyArray<{ name: string; what: string; writes?: boolean }> = [
  { name: "get_strategy_version", what: "Reads a strategy: its rules in words, numbers and open problems." },
  { name: "get_course_evidence", what: "Searches your library and rule cards, with the exact place and whether you approved them." },
  { name: "get_news_context", what: "Reads the calendar as it was known at one moment." },
  { name: "get_wave_observation", what: "Reads the state of a market at one moment, from closed bars only." },
  { name: "get_replay_case", what: "Reads a paper session at its clock. A blind session stays blind." },
  { name: "get_adapter_health", what: "Reads which connections work, the kill switch, and what is not ready." },
  { name: "submit_observation", what: "Stores a note about price behaviour or an engine mistake, marked as written by a tool.", writes: true },
  { name: "submit_paper_result", what: "Stores a paper result made elsewhere as an unverified note. It stays out of your journal and statistics.", writes: true },
  { name: "submit_research_hypothesis", what: "Stores an idea to test. It changes no rule and starts no test.", writes: true },
  { name: "request_review", what: "Asks the eight built-in reviewers about the setup of a session. The verdict is advice.", writes: true },
];
