# 79. Web JavaScript Adapter and Loading Progress v1

**Status: NORMATIVE for Web Host**

Conceptual Promise API: `Auralia.create()`, `mountBank(url,{onProgress})`, `playDefault()`.

Mount stages: FetchingIndex, ValidatingIndex, FetchingMetadata, DecodingMetadata, PreparingPlugins, Ready.

Progress contains stage, bytesLoaded, bytesTotal|null, resourcesReady, resourcesTotal|null. `Ready` means Bank published, default entry metadata resolved, required processors prepared and mandatory default prefetch satisfied when requested.

Promise errors expose AuraliaResult, stage and ResourceId when known. Browser autoplay/user-gesture policy is Host/UI policy. HTTP Range preferred; full-download cache fallback is allowed.
