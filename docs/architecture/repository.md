# Diseño del repositorio

## Estado actual (F2 y F3 completados, 0.3.1)

Existe el workspace Rust con `crates/neosdk-{core,http,oidc,neoid,session,neoserver}` y la
fachada `neosdk`, `fixtures/`, `tools/conformance`, tres ejemplos, `xtask` y la CI. NeoHub es el
piloto F2 y NeoDNS el segundo consumidor migrado a `neoid` + `session`; `neosdk-neoserver`
implementa el contrato v1 de F3 validado por NeoHub H7 y NeoDNS. No hay paquetes publicados en
registros.

## Estructura objetivo

```text
NeoSDK/
├── README.md                  # presentación, estado, mapa de documentación
├── CHANGELOG.md               # Keep a Changelog; [Unreleased] en cada PR
├── CONTRIBUTING.md            # flujo, ramas, commits, criterios
├── SECURITY.md                # reporte privado de vulnerabilidades
├── AGENTS.md                  # guía operativa para desarrollo asistido
├── LICENSE                    # Apache-2.0
├── deny.toml                  # política de dependencias/licencias/avisos (F1)
├── rust-toolchain.toml        # toolchain fijada (Rust 1.90, edition 2024) (F1)
├── rustfmt.toml
├── Cargo.toml                 # workspace Rust (F1)
│
├── crates/
│   ├── neosdk/                # fachada pública y features
│   ├── neosdk-core/           # errores, config, redacción, versión, primitivas
│   ├── neosdk-http/           # cliente HTTP seguro
│   ├── neosdk-oidc/           # RP OIDC/OAuth 2.0 genérico
│   ├── neosdk-neoid/          # perfil NeoID y claims/permisos
│   ├── neosdk-session/        # cookies, CSRF, tokens opacos, cifrado de secretos
│   └── neosdk-neoserver/      # cliente NeoServer opcional
│
├── fixtures/
│   ├── oidc/                  # vectores neutrales: authorize/token/JWKS/errores
│   ├── neoid/                 # claims, scopes, organizaciones y casos negativos
│   └── http/                  # problem+json, reintentos, versionado/capabilities
│
├── tools/
│   └── conformance/           # ejecutor Rust de fixtures y arnés de OP simulado
│
├── examples/
│   ├── axum-confidential/     # backend con sesión de aplicación y PKCE
│   ├── native-public-pkce/    # app/backend que canjea con verifier (sin secreto)
│   └── neoserver-client/      # cliente opcional con capabilities/errores
│
├── docs/
│   ├── purpose.md
│   ├── architecture/
│   │   ├── overview.md
│   │   ├── modules.md
│   │   ├── modules.toml       # allowlist para xtask check-arch (F1)
│   │   ├── public-api.md
│   │   └── repository.md
│   ├── integrations/
│   │   ├── ecosystem.md
│   │   ├── neoid.md
│   │   └── neoserver.md
│   ├── security/
│   │   ├── threat-model.md
│   │   └── controls.md
│   ├── examples.md
│   ├── development.md
│   ├── roadmap.md
│   ├── adr/
│   └── assets/
│       ├── logo.svg
│       └── logo-wide.svg
│
└── .github/
    ├── workflows/ci.yml       # fmt, clippy, test, conformance, deny, docs, release (F1)
    ├── ISSUE_TEMPLATE/        # issue con objetivo/criterios de aceptación
    └── pull_request_template.md
```

No se crean directorios vacíos artificiales ni capas que no tengan un responsable claro. F1 ya
está implementado: existen `crates/` (core, http, oidc, neoid y fachada), `fixtures/`,
`tools/conformance`, `examples/`, `xtask/` y `.github/workflows/ci.yml`. `session` está en
0.2.0, `neoserver` se añadió en 0.3.0 y `0.3.1` corrige la auditoría de seguridad.

## Responsabilidad de cada directorio

| Ruta | Responsabilidad | Qué no debe contener |
|---|---|---|
| `crates/neosdk-*` | Código Rust y tests unitarios de cada módulo | Reglas de negocio de aplicaciones, esquemas SQL de apps, UI |
| `crates/neosdk` | Fachada estable, features, reexportaciones y ejemplos doc | Implementación duplicada de los módulos |
| `fixtures/` | Datos neutrales al lenguaje para conformidad | Secretos reales, claves privadas de producción, tokens válidos reales |
| `tools/conformance` | Ejecutor de vectores y OP simulado para tests | Dependencia de runtime en consumidores |
| `examples/` | Ejemplos compilables y mínimos por caso de uso | Framework de aplicación completo ni configuración de producción |
| `docs/` | Propósito, arquitectura, integraciones, seguridad, operación y ADRs | Documentación autogenerada que sustituya al código |
| `docs/adr/` | Decisiones con contexto, decisión y consecuencias | Notas de reunión sin decisión |
| `.github/` | CI/CD, plantillas de issue/PR y política de contribución | Secretos, runners autohospedados no documentados |
| Raíz | Gobierno del repo, licencia, changelog, seguridad | Código de aplicación |

## Elección del repositorio único por workspace

- Un solo repositorio con workspace Cargo permite versionar y testear los módulos juntos,
  compartir fixtures y mantener una única puerta de CI.
- No se crea un monorepo con las aplicaciones: cada producto mantiene su repo, su release y sus
  permisos. NeoSDK se consume como dependencia versionada (crates.io/registro interno o Git tag),
  no como submódulo editable.
- La fachada `neosdk` permite a un consumidor fijar una versión y aun así usar solo las features
  que necesita.
- Si el futuro requiere adaptadores TypeScript/Kotlin, podrán vivir en este repo bajo
  `packages/`/`android/` o en repositorios separados según su ciclo de release; se decidirá con
  un ADR cuando exista el primer consumidor real.

## Herramientas de desarrollo previstas

| Herramienta | Uso |
|---|---|
| Rust 1.90 / edition 2024 | Implementación canónica y MSRV inicial |
| `cargo fmt --all --check` | Formato obligatorio |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | Lints estrictos; `unsafe_code = "forbid"`, `missing_docs = "warn"` |
| `cargo test --workspace --all-features` | Unitarios e integración sin red externa |
| `cargo test --workspace --all-features -- --include-ignored` con `TEST_DATABASE_URL` | Si algún adaptador de ejemplo usa PostgreSQL; el SDK en sí no requiere BD |
| `cargo run -p xtask -- check-arch` | Verifica la allowlist de dependencias internas |
| `cargo run -p xtask -- check-lines` | Falla si algún `.rs` supera 600 líneas (refactorizar antes del umbral) |
| `cargo deny check` | Avisos de seguridad, licencias y fuentes |
| `cargo doc --workspace --no-deps` con `RUSTDOCFLAGS=-D warnings` | Documentación de API sin enlaces rotos |
| `tools/conformance` | Vectores OIDC/NeoID/HTTP compartidos |
| `cargo semver-checks` (cuando haya 1.0 o se publique) | Detección de cambios incompatibles en API pública |
| Node 24 + pnpm 11.25 | Solo si en el futuro se añade un paquete TypeScript; no se usa hoy |
| Gradle/JDK 17 | Solo si en el futuro se añade un adaptador Android; no se usa hoy |

## Documentación y ADRs

- `README.md` orientado a desarrolladores e integradores: qué es, qué no es, inicio rápido futuro
  y mapa de documentación.
- `docs/adr/` con numeración secuencial, estado (`propuesto`, `aceptado`, `reemplazado`), fecha,
  contexto, decisión, consecuencias y referencias. Un cambio de contrato público o de seguridad
  exige ADR.
- `CHANGELOG.md` sigue Keep a Changelog; cada PR actualiza `[Unreleased]`. Los releases usan
  SemVer y tags `vX.Y.Z`.
- `CONTRIBUTING.md` define issue primero, rama por tarea (`feat/`, `fix/`, `docs/`, `security/`,
  `refactor/`), Conventional Commits y verificación local antes de PR.
- `SECURITY.md` indica reporte privado y alcance; no se abren issues públicas con detalles de
  vulnerabilidad.
- La identidad visual (símbolo geométrico azul `#1f5fa8`, tipografía sobria, documentación en
  español) se mantiene en `docs/assets/`; el paquete de UI no se duplica porque la interfaz es
  responsabilidad de NeoUI o de la app.
