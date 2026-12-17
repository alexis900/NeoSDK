# Desarrollo, pruebas, versionado y CI/CD

> Este documento describe la estrategia de desarrollo. F1, la parte de F2 (`session` + piloto
> NeoHub) y el cliente `neoserver` de F3 están implementados con CI ejecutable; el segundo
> consumidor de F2 y la validación de F3 por dos consumidores están pendientes de spike.

## Toolchain y requisitos

- **Rust** como implementación canónica: edition 2024, MSRV inicial 1.90, toolchain fijada con
  `rust-toolchain.toml` cuando exista el workspace (F1).
- **Node 24 + pnpm 11.25** solo si en el futuro se añade un paquete TypeScript; no se introduce
  Node 20 ni imágenes obsoletas.
- **JDK 17 + Gradle** solo si en el futuro se añade un adaptador Android.
- **PostgreSQL 17** solo para tests de ejemplos/adaptadores que lo requieran; el núcleo del SDK
  no necesita base de datos.
- Sin `unsafe` (`unsafe_code = "forbid"`), `missing_docs = "warn"`, Clippy `all` como `deny`.

## Estrategia de pruebas

```mermaid
flowchart TB
  U[Unitarios<br/>core, crypto, cookies, errores] --> C[Conformidad<br/>fixtures OIDC/NeoID/HTTP]
  C --> OP[Integración con OP simulado<br/>login, JWKS, refresh, revoke, logout]
  OP --> E[Ejemplos compilados<br/>Axum, cliente nativo, NeoServer simulado]
  E --> S[Seguridad negativa<br/>state/nonce/alg/CSRF/TLS/fugas]
```

1. **Unitarios**: validación de configuración, generación/hash/cifrado de secretos, cookies y
   CSRF, redacción, parseo `problem+json`, reintentos/backoff, normalización de claims.
2. **Conformidad neutral**: fixtures JSON en `fixtures/oidc`, `fixtures/neoid`, `fixtures/http`
   que describen entradas y resultados esperados (tokens firmados con claves de prueba, JWKS,
   respuestas `problem+json`, casos de capacidades). `tools/conformance` los ejecuta contra Rust;
   futuros adaptadores TS/Kotlin deben ejecutar los mismos ficheros.
3. **Integración con OP simulado**: servidor Axum de pruebas que implementa authorization code de
   un solo uso, PKCE, JWKS con rotación de `kid`, nonce, refresh rotatorio con detección de
   reutilización, revocación, UserInfo, logout y errores. Sin red externa ni credenciales reales.
4. **Ejemplos**: cada example del repo se compila y se prueba con el OP/servidor simulado; sirve
   como documentación ejecutable.
5. **Seguridad negativa**: obligatoria en cada PR que toque OIDC, sesión, TLS o redacción (lista
   en `docs/security/controls.md`).
6. **Propiedades/fuzzing dirigido**: parseo de respuestas no confiables (problem+json, claims
   adicionales, JWKS malformado, URLs de redirect) con límites de tamaño; no fuzzear primitivas
   criptográficas propias inexistentes.
7. **Compatibilidad**: cuando exista API pública estable o `0.x` con consumidores, ejecutar
   `cargo semver-checks` contra el último tag y revisar el diff de API en CI.
8. **Documentación**: `cargo doc --workspace --no-deps` con `RUSTDOCFLAGS="-D warnings"` y
   doctests; enlaces de `docs/` revisados cuando haya herramientas disponibles.

Los tests que requieren servicios externos (por ejemplo un adaptador de ejemplo con PostgreSQL)
se marcan `#[ignore]` y se ejecutan en CI con `TEST_DATABASE_URL` como en el resto del ecosistema;
el SDK en sí debe poder testearse sin base de datos ni red.

## Orden de verificación local

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo run -p neosdk-conformance -- fixtures/
cargo run -p xtask -- check-arch
cargo run -p xtask -- check-lines
cargo deny check
cargo doc --workspace --no-deps
```

### Presupuesto de dependencias y tamaño

- `neosdk-core` no depende de HTTP, SQL ni runtime de aplicación.
- La feature `neoid` añade `http`/`oidc`/`neoid` (`reqwest`/`rustls`, `jsonwebtoken`); `session`
  aporta tokens opacos, hash, CSRF y `TokenCipher` sobre `core`; `neoserver` es opt-in y no lo
  arrastra ninguna otra feature.
- Los consumidores pueden usar `default-features = false` y activar solo lo necesario; ningún
  dominio de aplicación (catálogo, sync, UI) entra en el SDK.
- Todos los ficheros `.rs` se mantienen por debajo de 600 líneas (`cargo run -p xtask --
  check-lines`).

### Límite de tamaño de ficheros

Ningún fichero de código `.rs` puede superar las **600 líneas**. Si un fichero se acerca al
umbral (500–600), se extrae un módulo, se separan pruebas/arnés o se simplifica antes de seguir.
`cargo run -p xtask -- check-lines` falla en local y en CI si se supera.

Antes de llamar a un cambio terminado se ejecuta todo lo aplicable y se muestra la evidencia.

## CI/CD

Etapas previstas en `.github/workflows/ci.yml` (se creará en F1):

1. Checkout con credenciales mínimas y acciones fijadas por SHA.
2. `cargo fmt --all --check`.
3. `cargo clippy --workspace --all-targets --all-features -- -D warnings`.
4. `cargo test --workspace --all-features` (unitarios/conformidad/OP simulado).
5. Tests ignorados con PostgreSQL 17 migrado si hay ejemplos que lo requieran.
6. `cargo run -p xtask -- check-arch` (allowlist de dependencias internas).
7. `cargo run -p xtask -- check-lines` (máximo 600 líneas por fichero `.rs`).
8. `cargo deny check` (avisos, bans, licencias, fuentes).
9. `cargo doc` con warnings como error y compilación de ejemplos.
10. `tools/conformance` contra los fixtures versionados.
11. En tags: `cargo semver-checks` si procede, construcción reproducible, publicación desde CI
    con credenciales de release de solo ese paso y creación de GitHub Release con CHANGELOG.

No se publican paquetes desde una máquina local ni se guardan tokens de publicación en el repo.

## Versionado y compatibilidad

Política SemVer (ver ADR-0007):

- `0.0.x`: cambios internos sin API pública relevante.
- `0.x.0`: hitos funcionales; durante `0.x` puede haber cambios incompatibles, pero deben estar
  anunciados en CHANGELOG con guía de migración y, cuando sea posible, deprecación previa.
- `1.0.0`: primera API estable con compatibilidad hacia atrás; retirar APIs exige versión mayor,
  periodo de deprecación y ADR.
- Versión única del workspace Rust para todos los crates, sincronizada con `CHANGELOG.md` y tag
  `vX.Y.Z`; si en el futuro hay paquetes TS/Kotlin, cada uno mantiene su versión y declara la
  versión de contrato/`neosdk` compatible.
- La versión de protocolo/contrato (OIDC de NeoID, API de NeoServer) se documenta por separado;
  el SDK no finge compatibilidad con versiones que no ha probado.
- MSRV se declara y se prueba en CI; subirla es cambio menor en `0.x` y puede ser mayor tras 1.0.
- Deprecaciones: `#[deprecated]`/nota en docs + entrada en CHANGELOG, mínimo un release menor de
  aviso antes de retirar (dos releases cuando sea posible).

## Distribución

- Publicación de crates Rust en crates.io (previa comprobación de disponibilidad de nombres) o en
  registro interno si el ecosistema lo decide; los consumidores fijan versión SemVer y usan
  `Cargo.lock` versionado.
- Tags `vX.Y.Z` en GitHub con release notes generadas desde `CHANGELOG.md`; nunca se consume una
  rama móvil ni un submódulo editable de NeoSDK.
- Documentación publicada con rustdoc/docs.rs y `docs/` versionada en el repo; ejemplos fijados a
  la versión del release.
- Los adaptadores futuros publican en su registro (`npm`, Maven) con la misma disciplina y
  fixtures de conformidad.
- El repositorio no duplica NeoUI ni componentes visuales; el símbolo azul `#1f5fa8` vive solo en
  `docs/assets/` para documentación.

## Flujo de contribución

- Issue primero con objetivo y criterios de aceptación verificables; una rama por tarea
  (`feat/`, `fix/`, `docs/`, `refactor/`, `security/`, `test/`, `chore/`). No se trabaja en
  `main`.
- Conventional Commits: `<type>(<scope>): <description>` en minúscula, imperativo, ≤72 caracteres;
  `security` como tipo permitido. Un cambio lógico por commit/PR.
- Todo cambio de API pública, modelo de seguridad, compatibilidad o decisión de alcance actualiza
  documentación/ADR y `CHANGELOG.md` en `[Unreleased]` en el mismo PR.
- Revisión obligatoria de seguridad para cambios en OIDC, cifrado, cookies/CSRF, TLS o
  dependencias; prohibido commitear secretos o material criptográfico real.
- Licencia Apache-2.0 para contribuciones; ver `CONTRIBUTING.md` y `LICENSE`.
