# Command Reference

The `leanspec` CLI is moving every command onto the **adapter abstraction**
(see [adapters.md](./adapters.md)). Some commands work on any adapter, some
only on markdown projects, and a few are not migrated yet:

- **Always call `leanspec capabilities` first.** It is fully adapter-aware
  and returns the active adapter's fields, enum values, and link types.
- When passing values to any command, use the values the adapter's
  capabilities advertise.
- Markdown-only commands (`rel`, `deps`, `validate`, `check`, `tokens`,
  `templates`, `split`, `compact`, `migrate`) error cleanly on any other
  adapter.
- **Not migrated yet:** `children`, `timeline`, `gantt`, `open`, `analyze`,
  `backfill` and `files` exit with an error ("not yet migrated to the
  adapter API", or "requires a markdown adapter" on other adapters). Use
  `leanspec rel <parent>` to see a spec's children. If you need one of the
  others, say it is unavailable rather than working around it silently.

Run `leanspec --help` or `leanspec <command> --help` for authoritative flag
documentation.

If `leanspec` is not on `PATH`, run it through npx as described in
[SKILL.md](../SKILL.md#start-every-session-with-capability-discovery).

## Session start — always

```bash
leanspec capabilities -o json   # discover the adapter's vocabulary
leanspec board                  # see the current project state
```

## Discovery

```bash
leanspec board
leanspec list
leanspec list --hierarchy
leanspec search "query"
leanspec view <spec>
```

## Create

```bash
leanspec create <slug>
leanspec create <slug> --title "Human readable title"
leanspec create <slug> --content "<full markdown body>"
```

Pass every known field in the same call. Field keys and allowed values come
from `leanspec capabilities` — never hard-code them. When the adapter is
markdown, the following flags are the common shorthand:

```bash
leanspec create <slug> --status <adapter-status-value>
leanspec create <slug> --priority <adapter-priority-value>
leanspec create <slug> --tags api,backend
leanspec create <slug> --parent <parent-id>
leanspec create <slug> --depends-on <id-a> <id-b>
leanspec create <slug> --assignee "Name"
```

## Update

```bash
leanspec update <id> --status <adapter-status-value>
leanspec update <id> --priority <adapter-priority-value>
leanspec update <id> --assignee "Name"
leanspec update <id> --add-tags api,backend
leanspec update <id> --remove-tags legacy
```

## Close / archive

```bash
leanspec archive <id>
leanspec archive <id-a> <id-b>
leanspec archive <id> --dry-run
```

Adapters differ: markdown transitions the item to its archived state;
future GitHub/ADO/Jira adapters will close the issue/work item.

## Relationships

```bash
leanspec rel <id>
leanspec rel add <child> --parent <parent>
leanspec rel add <parent> --child <child-a> <child-b>
leanspec rel rm <child> --parent
leanspec rel add <id> --depends-on <other>
leanspec rel rm <id> --depends-on <other>

leanspec deps <id>
leanspec deps <id> --upstream
leanspec deps <id> --downstream
leanspec deps <id> --depth 5
```

The legal link-type names come from `capabilities.link_types` — if the
adapter doesn't declare `depends_on`, for instance, that command will error.
`rel add` refuses a target that doesn't exist, a cycle, and a pair that would
be both parent/child and dependency, and stores links by full spec id.
`create --parent/--depends-on` keeps the target as typed, and warns when it
matches no spec.

## Validation & project overview

```bash
leanspec validate
leanspec validate <id>
leanspec validate --strict
leanspec validate --warnings-only

leanspec stats
leanspec stats --detailed
leanspec board --group-by status
leanspec board --by-parent
```

## Utilities

```bash
leanspec check            # detect duplicate spec numbers (exit 1) and gaps
leanspec check --fix      # preview renames only; nothing is changed
```

## Markdown-only commands

These operate on local files and only run against the markdown adapter.
They error cleanly on any other adapter.

```bash
leanspec tokens
leanspec tokens <id>
leanspec tokens <id> --verbose

leanspec split <id> --output "DESIGN.md:100-250"
leanspec compact <id> --remove "100-250"

leanspec migrate <input-path>
```

## Tooling & environment

```bash
leanspec init
leanspec init --yes

leanspec ui --port 3000
leanspec ui --no-open
```

## Output

Every command supports text and JSON:

```bash
leanspec <command> -o text     # default
leanspec <command> -o json     # parseable
```

## Notes

- Flags are kebab-case (`--check-deps`, `--group-by`).
- Use `rel` to mutate relationships; `rel <id>` and `deps` are read-only views.
