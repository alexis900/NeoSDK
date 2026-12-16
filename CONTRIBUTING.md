# Contribuir a NeoSDK

Gracias por contribuir. Este documento fija el flujo de trabajo; las reglas técnicas están en
[docs/development.md](docs/development.md) y las decisiones en [docs/adr/](docs/adr/).

## Principios

- **Issue primero.** No se implementa un cambio sin una issue con objetivo y criterios de
  aceptación verificables. GitHub Issues es la fuente de verdad del trabajo.
- **Rama por tarea.** `feat/`, `fix/`, `docs/`, `refactor/`, `security/`, `test/`, `chore/`.
  No se trabaja sobre `main`.
- **Cambio pequeño y coherente.** Un tema por PR; si cruza repositorios, cada uno mantiene su
  rama, versión y verificación con su PR.
- **Seguridad primero.** Sin `unsafe`, sin secretos en el repo, logs, tests, fixtures o capturas.
  Los cambios de OIDC, criptografía, cookies/CSRF, TLS o dependencias requieren revisión de
  seguridad y pruebas negativas.
- **Documentación viva.** Todo cambio de API pública, seguridad, compatibilidad o alcance
  actualiza el documento correspondiente o añade ADR y `CHANGELOG.md` en `[Unreleased]` en el
  mismo PR.
- **Licencia.** Las contribuciones se distribuyen bajo Apache-2.0; al enviar un PR aceptas ese
  término.

## Flujo

1. Abre o toma una issue con criterios de aceptación.
2. Crea una rama desde `main` con el prefijo adecuado.
3. Implementa y añade tests; en fase 0 (diseño) solo documentos y ADRs.
4. Verifica localmente todo lo aplicable:

   ```bash
   # Cuando exista código (F1):
   cargo fmt --all --check
   cargo clippy --workspace --all-targets --all-features -- -D warnings
   cargo test --workspace --all-features
   cargo run -p xtask -- check-arch
   cargo run -p xtask -- check-lines
   cargo deny check
   cargo doc --workspace --no-deps
   ```

   En fase 0, revisa enlaces internos, coherencia con los ADRs y que no se haya introducido
   código ni promesas no validadas.
5. Abre el PR describiendo qué cambia y dónde se verificó; referencia `Fixes #N` si cierra la
   issue. No hagas push de secretos ni de artefactos generados.

## Commits

Conventional Commits: `<type>(<scope>): <description>`.

- Tipos: `feat`, `fix`, `docs`, `test`, `refactor`, `build`, `ci`, `chore`, `perf`, `security`.
- Asunto en minúscula, imperativo, sin punto final, ≤72 caracteres.
- Cuerpo solo si añade contexto (qué y por qué), envuelto a 72 columnas; sin relleno.
- Cambios incompatibles: `!` tras tipo/scope y footer `BREAKING CHANGE:`.
- Referencias: `Refs: #N`, `Fixes #N`, `Closes #N`.
- No menciones herramientas de IA en el mensaje.

## Código (cuando exista)

- Rust edition 2024, MSRV 1.90, `unsafe_code = "forbid"`, `missing_docs = "warn"`.
- Dependencias mínimas y mantenidas; justificar cualquier dependencia nueva en el PR.
- No exponer tipos de terceros en la API pública sin acuerdo previo.
- Documentación en español; identificadores y código en inglés.
- Cada crate respeta la dirección de dependencias de
  [docs/architecture/modules.md](docs/architecture/modules.md); una arista nueva exige
  actualizar `docs/architecture/modules.md`, `modules.toml` y el ADR si procede.
- Ningún fichero de código `.rs` supera las 600 líneas; cuando un fichero se acerca al umbral se
  refactoriza o divide antes de seguir. `cargo run -p xtask -- check-lines` lo comprueba.

## Revisión

- Comportamiento y criterios de aceptación cubiertos por tests demostrables.
- Riesgo de seguridad evaluado; sin secretos ni datos personales innecesarios.
- Compatibilidad y SemVer valorados; CHANGELOG actualizado.
- Documentación y ADR coherentes con el cambio.
- Revisión amable y concreta; un PR pequeño se revisa antes y mejor.
