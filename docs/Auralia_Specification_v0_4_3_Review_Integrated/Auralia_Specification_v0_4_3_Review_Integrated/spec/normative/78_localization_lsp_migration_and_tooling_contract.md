# 78. Localization Workflow, LSP and Migration Tooling

**Status: NORMATIVE for Authoring/Studio Tooling**

Localization should use language-specific Work Units (`Voice.ja-JP.aur`, etc.) while language-independent Event structure stays in Content. Default subtitle ownership is external game localization text; Auralia stores subtitle key and validates audio/key mapping. Dynamic sentence/phrase assembly is FUTURE.

Auralia LSP shares compiler semantic model and must support syntax/type diagnostics, property/enum/symbol/media completion, go-to-definition, references, RenameSymbol, hover type/unit/default, and Code Actions for missing/duplicate AuthoringId.

Canonical source ID stays UUID text; Studio/LSP SHOULD dim/fold `@id(...)` visually rather than inventing another source identity syntax.

`auralia migrate --to <version>` parses old version and emits reviewable Semantic Transactions. Mixed versions may be opened read-only for migration analysis but cannot build/edit as one project.

Studio provides Game Audio, Interactive Music and Standalone/Web templates.
