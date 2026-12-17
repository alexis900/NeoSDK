# NeoSDK — Guía del repositorio

NeoSDK es la biblioteca de integración compartida del ecosistema Neo: primitivas OIDC/OAuth 2.0
para NeoID, cliente HTTP seguro, errores/configuración y cliente opcional de NeoServer. **No** es
un proveedor de identidad, un gateway, un motor de sincronización ni una biblioteca de interfaz.

## Estado

F1–F3 implementados y auditados en `0.3.1`: workspace Rust con `core`, `http`, `oidc`, `neoid`,
`session`, `neoserver` y fachada `neosdk`, fixtures/conformance, ejemplos, `xtask` y CI/release.
El alcance y las decisiones están en [docs/purpose.md](docs/purpose.md) y [docs/adr/](docs/adr/).

## Reglas permanentes

1. **Issue primero.** Nada se implementa sin una issue con objetivo y criterios de aceptación
   verificables. GitHub Issues es la fuente de verdad; no hay hoja de ruta paralela.
2. **Rama por tarea.** `feat/`, `fix/`, `docs/`, `refactor/`, `security/`, `test/`, `chore/`.
   No se trabaja sobre `main`.
3. **Librería, no servicio.** NeoSDK se compila dentro de cada aplicación; no añade procesos,
   base de datos compartida, gateway ni runtime obligatorio.
4. **NeoID manda en identidad.** No se crean usuarios, contraseñas, organizaciones, roles ni
   sesiones SSO propias. Se consume OIDC/OAuth 2.0; los permisos y el `org_id` vienen de NeoID.
5. **Aplicaciones autónomas.** Cada aplicación conserva su dominio, persistencia, UI y política
   de sesión/datos. NeoServer y NeoID son opcionales según el producto (NeoReader y NeoLists).
6. **Fronteras de módulos.** La dirección de dependencias de
   [docs/architecture/modules.md](docs/architecture/modules.md) se verifica con `cargo xtask
   check-arch`. Una arista nueva exige actualizar la allowlist y, si es estructural, un ADR.
7. **Reutilización demostrada.** Una capacidad entra en el SDK si la usan al menos dos
   consumidores reales con el mismo contrato, o si es una primitiva de seguridad aislada. No se
   abstrae dominio de una sola aplicación (sync de NeoLists, catálogo de NeoStore, etc.).
8. **Seguridad por defecto.** TLS estricto sin opción insegura; CA interna solo como PEM raíz
   explícita; sin `unsafe`; `SecretString` redactado; tokens fuera de logs/errores/URLs; PKCE
   S256, `state`, `nonce`, JWKS RS256 y validación de claims obligatorios. Ver
   [docs/security/controls.md](docs/security/controls.md).
9. **Sin secretos en el repositorio.** Nunca se commitean claves, tokens, contraseñas, `.env` ni
   certificados reales. Los fixtures usan claves de prueba ficticias.
10. **Sin abstracciones prematuras.** No FFI, traits con una sola implementación sin segundo
    consumidor, wrappers de utilidades ni capas de UI. NeoUI no se duplica; la identidad visual del
    repo (azul `#1f5fa8`) vive solo en `docs/assets/`.
11. **Compatibilidad y documentación viva.** SemVer y CHANGELOG en `[Unreleased]` en cada PR; todo
    cambio de API pública, seguridad o compatibilidad actualiza su documento o añade ADR.
12. **Idioma.** Documentación y textos de producto en español; identificadores, tipos, tablas y
    código en inglés.
13. **Ficheros de código acotados.** Ningún fichero `.rs` puede superar las **600 líneas**;
    refactorízalo o divídelo antes de llegar al umbral. `cargo xtask check-lines` lo verifica en
    local y en CI.

## Verificación

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo run -p neosdk-conformance -- fixtures
cargo run -p xtask -- check
cargo deny check
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps
```

Los tests que requieran PostgreSQL se marcan `#[ignore]` y se ejecutan con `TEST_DATABASE_URL`.
El SDK en sí no debe necesitar base de datos ni red externa para sus tests.

## Mapa

- `crates/neosdk-core`, `neosdk-http`, `neosdk-oidc`, `neosdk-neoid`, `neosdk-session`,
  `neosdk-neoserver`, fachada `neosdk`.
- `fixtures/`, `tools/conformance`, `examples/`, `docs/`, `docs/adr/`, `.github/`.

## Commits y PRs

- Conventional Commits: `<type>(<scope>): <description>`; asunto en minúscula, imperativo, ≤72
  caracteres.
- Tipos: `feat`, `fix`, `docs`, `test`, `refactor`, `build`, `ci`, `chore`, `perf`, `security`.
- Ámbitos: `core`, `http`, `oidc`, `neoid`, `session`, `neoserver`, `conformance`, `docs`,
  `repo`.
- Un commit, un cambio coherente. `Closes #N` solo si se cumplen todos los criterios.
- Remoto previsto `github.com/alexis900/NeoSDK`; autenticación con `gh` por HTTPS.

## Licencia

Apache-2.0. Las contribuciones se distribuyen bajo ese término.
