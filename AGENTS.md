# Repository editing rules

Before task completion, review every documentation and comment addition or edit,
including to this file. Limit review to affected content and relevant dependencies.

- Make targeted cuts to filler, redundancy, and unnecessary qualifiers. Combine
  statements only when meaning, scope, applicability, and precedence match.
- Preserve technical meaning, intent, constraints, invariants, requirements,
  prohibitions, exceptions, conditions, meaningful qualifiers, ordering, dependencies,
  normative terms (MUST, SHOULD, MAY), verification steps, paths, commands, references,
  statuses, and decisions.
- Keep functional code, machine-readable directives, annotations, and tooling-sensitive
  comments unchanged.
- Prioritize accuracy, completeness, and clarity over brevity. Keep text when
  equivalence is uncertain or the gain is negligible.
- Verify the diff for omissions, new assumptions, weakened requirements, and behavior changes.

# Tooling

- Always use `bun` instead of `npm` wherever possible.
- Write scripts in TypeScript (run with `bun`) instead of Python.
