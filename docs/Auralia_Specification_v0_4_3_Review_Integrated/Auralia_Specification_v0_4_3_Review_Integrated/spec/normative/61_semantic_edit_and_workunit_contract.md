# 61. Semantic Edit and Work Unit Contract v1

**Status: NORMATIVE for Studio**

One `.aur` file is one physical Work Unit/P4 boundary. A logical folder may merge multiple Work Units.

Per-file hash is SHA-256(file bytes). ProjectRevision is a Merkle root over sorted `(normalized path, file hash)` leaves. Semantic Transaction records base root plus **touched-file expected hashes**; commit conflicts only if a touched file changed, so unrelated saves do not invalidate AI/editor work.

Transaction operations include Create/Delete/Move, RenameSymbol, SetDisplayName, Set/UnsetProperty, reference add/remove, reorder and subtree replacement.

RenameSymbol is an explicit multi-file refactor. SetDisplayName touches Presentation metadata only.

All required Work Units are acquired/checkable before mutation. Studio must show the complete file list before P4 checkout; partial transaction apply is forbidden.

One committed transaction = one Undo.

Duplicate/missing AuthoringId produces diagnostic + explicit Code Action; no silent ID mutation.

AI uses the same transactions and must record author/reason. Recommended human-confirm thresholds: >20 declarations or >5 files. On touched-file conflict, AI may re-read/replan once; no silent overwrite loop.

## AI proposal selection and preview

Studio presents AI changes as semantic operations. User may deselect operations; Apply then constructs and validates a **new atomic transaction containing only selected operations**. Audio-affecting tunable changes SHOULD preview through Live Tuning before source commit. Non-tunable structural changes use Preview Runtime/temporary build.
