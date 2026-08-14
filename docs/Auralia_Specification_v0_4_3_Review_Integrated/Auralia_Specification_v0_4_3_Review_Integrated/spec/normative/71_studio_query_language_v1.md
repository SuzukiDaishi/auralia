# 71. Auralia Studio Query Language v1

**Status: NORMATIVE for Studio**

One query syntax is shared by Content filter, Reference Viewer, Profiler, Voice Decision Log and Bank Inspector.

`term := [-](field:value | field comparison number | bare)`; comparisons `> >= < <= =`.
Core fields: name, type, path, domain, workunit, category, bus, bank, codec, state, voice, cpu, memory, size, property, override, inherited, ref, depends_on, included_by, plugin, locale.

Unknown field is a query diagnostic, not a silent bare-term fallback.
