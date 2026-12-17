# Architecture Decision Records

Decisiones de arquitectura de NeoSDK. Formato: contexto, decisión, consecuencias y referencias.
Una decisión aceptada no se edita para cambiar su sentido: se sustituye por otra con estado
`reemplazado`.

| ADR | Estado | Decisión |
|---|---|---|
| [0001](0001-purpose-and-boundaries.md) | Aceptado | Propósito, alcance y límites de NeoSDK |
| [0002](0002-rust-canonical-adapters.md) | Aceptado | Rust canónico y adaptadores delgados por lenguaje |
| [0003](0003-modules-and-feature-flags.md) | Aceptado | Módulos, features opt-in y criterios de extracción |
| [0004](0004-neoid-integration.md) | Aceptado | Integración con NeoID como consumidor OIDC/OAuth 2.0 |
| [0005](0005-neoserver-optional.md) | Aceptado | NeoServer opcional, contrato versionado y sync fuera del SDK |
| [0006](0006-security-baseline.md) | Aceptado | Línea base de seguridad y política de secretos |
| [0007](0007-versioning-and-release.md) | Aceptado | SemVer, compatibilidad, distribución y deprecación |
| [0008](0008-repository-and-ci.md) | Aceptado | Repositorio único, estructura, CI y licencia |
| [0009](0009-neoserver-client-contract-v1.md) | Aceptado | Contrato inicial v1 del cliente NeoServer y auth M2M no soportada |
