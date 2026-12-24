import type { RuleProviderInfo } from "./types";

export const RULE_PROVIDERS: RuleProviderInfo[] = [
  { id: "openwork", label: "OpenWork", directory: ".openwork/rules" },
  { id: "trae", label: "Trae", directory: ".trae/rules" },
  { id: "qoder", label: "Qoder", directory: ".qoder/rules" },
  { id: "opencode", label: "OpenCode", directory: ".opencode/rules" },
  { id: "codebuddy", label: "CodeBuddy", directory: ".codebuddy/rules/project-rules" },
  { id: "claude", label: "Claude Code", directory: ".claude/rules" },
  { id: "dsh", label: "DSH", directory: ".dsh/rules" },
];
