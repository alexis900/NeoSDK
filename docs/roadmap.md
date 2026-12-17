# Roadmap por fases

Hitos pequeños con puerta de salida objetiva. No se avanza sin cumplirla. La fuente de trabajo
operativa serán GitHub Issues del repo `NeoSDK`; este documento fija el orden y las condiciones.

```text
F0 Diseño ─► F1 Núcleo OIDC/NeoID ─► F2 Sesión + piloto ─► F3 NeoServer ─► F4 Adaptadores ─► F5 1.0
                                                   │
                                                   └─ Sync/eventos: solo con ADR y dos consumidores
```

## F0 — Diseño fundacional (completado 2026-12-16)

**Objetivo:** definir propósito, límites, relación con NeoID/NeoServer, arquitectura, seguridad y
ADR antes de escribir código.

**Entregables:** README, propósito, revisión de NeoHub/NeoDNS/NeoStore/NeoLists/NeoReader,
arquitectura y módulos, contratos preliminares, estrategia de seguridad/pruebas/CI, roadmap y
ADRs 0001–0008.

**Puerta de salida:**
- Revisión y aceptación del diseño por los responsables de al menos NeoHub, NeoDNS, NeoStore y
  NeoLists.
- Confirmado el primer piloto (candidato preferente: NeoHub o NeoDNS) y un segundo consumidor que
  valide la abstracción.
- ADRs aceptados; issues iniciales creadas con criterios verificables.
- Sin código de producción ni paquetes publicados todavía.

## F1 — Núcleo, OIDC y perfil NeoID (0.1.0, implementado 2026-12-17)

**Estado:** implementado en `crates/neosdk-*`, `fixtures/`, `tools/conformance`, `examples/` y
`xtask/`, con CI y verificación local en verde; revisado con consumidores en F2/F3 y auditado en
0.3.1.

**Objetivo:** primitivas reutilizables testeadas contra un OP simulado, sin persistencia ni
integración en aplicaciones todavía.

**Alcance:**
- Workspace Rust, toolchain, lints, `deny.toml`, `xtask check-arch`, CI.
- `neosdk-core`: errores, configuración/validación, `SecretString`, redacción, versión,
  utilidades criptográficas básicas.
- `neosdk-http`: builder TLS estricto, CA PEM adicional, timeouts, límites, `problem+json`,
  reintentos idempotentes, correlación.
- `neosdk-oidc`: PKCE, authorization URL, canje confidencial y público, discovery/endpoints,
  JWKS con caché/refresco, validación de ID token, refresh, UserInfo, revoke, end-session.
- `neosdk-neoid`: perfil de claims/organización/permisos, scopes, errores `Unsupported` para
  capacidades ausentes, flujo público tipo NeoLists.
- `neosdk` fachada con features; fixtures neutrales y `tools/conformance`; ejemplos mínimos y
  documentación de API.

**Puerta:** matriz de tests negativos OIDC en verde; `cargo deny`, clippy, fmt, docs y
`check-arch` verdes; una app piloto puede importar el crate y reproducir su flujo actual sin
regresiones; los fixtures son autosuficientes y no requieren red externa.

## F2 — Primitivas de sesión y piloto de adopción (0.2.0, completado 2026-12-17)

**Estado:** `neosdk-session` implementado; **NeoHub** es el piloto (`neohub-identity` consume
`neosdk::neoid` + `neosdk::session`; sin OIDC/criptografía/cookies duplicadas y con sus 10 tests
de integración en verde) y **NeoDNS** es el segundo consumidor (`neodns-auth` migrado a NeoSDK
`0.3.0`: discovery, autorización, canje, refresh, JWKS, UserInfo, revocación, logout, tokens
opacos/hash, CSRF y `TokenCipher`; sin `openidconnect` ni AES-GCM propio y manteniendo su API
pública). NeoDNS conserva su tabla de sesiones, política de revalidación y nombres de cookie
configurables como diferencias documentadas. Presupuesto de dependencias: `neoid` aporta
`http`/`oidc`/`neoid` (reqwest, jsonwebtoken), `session` solo añade primitivas sobre `core`, y
`neoserver` es opt-in; ningún módulo de dominio de aplicación entra en el SDK. Todos los `.rs`
respetan el límite de 600 líneas (`xtask check-lines`).

**Objetivo:** validar que la abstracción se sostiene en un consumidor real y preparar el segundo.

**Alcance:**
- `neosdk-session`: tokens opacos/hash, cookies `__Host-`, CSRF doble envío, `Origin` estricto,
  `TokenCipher` de `neosdk-core` AES-256-GCM/HKDF/AAD versionado.
- Migrar un piloto real (NeoHub o NeoDNS) para eliminar su copia duplicada de OIDC/criptografía/
  cookies manteniendo sus endpoints, sesión, auditoría y tests actuales.
- Spike de integración de un segundo consumidor (NeoDNS/NeoStore/NeoLists) que demuestre que la
  API sirve sin arrastrar dominio ajeno; documentar diferencias (JWT local de NeoLists, HMAC de
  NeoStore, rol de GitHub OIDC en NeoStore).
- Ejemplos Axum confidencial y flujo nativo público/backend.

**Puerta:** piloto en producción interna con tests y revisión de seguridad; segundo consumidor
compila una integración de prueba sin modificar la API pública de forma incompatible; no queda
duplicada criptografía no trivial en el piloto; presupuesto de dependencias y tamaño documentado.

## F3 — Cliente NeoServer (0.3.0, completado 2026-12-17)

**Estado:** `neosdk-neoserver` implementado con contrato de transporte v1 congelado en
[ADR-0009](adr/0009-neoserver-client-contract-v1.md), fixtures/conformance, ejemplo, tests contra
servidor simulado y validación por dos consumidores potenciales: NeoHub H7
(`tools/neoserver-validation`, feed de actividad con cursor/ETag/ack idempotente) y NeoDNS
(`tools/neoserver-validation`, `neodns_core::Zone` con paginación y patch ETag), ambos compilando
contra la feature mínima `neoserver` y en verde.

**Objetivo:** cliente opcional para la API de NeoServer cuando exista su contrato.

**Alcance:**
- `neosdk-neoserver`: configuración, versionado, `capabilities`, `problem+json`, paginación por
  cursor, ETag/If-Match, `Retry-After`, reintentos idempotentes, bearer token delegado.
- Servidor simulado y fixtures HTTP; ejemplo de cliente.
- Análisis explícito de auth máquina-a-máquina según el estado de NeoID; `Unsupported` hasta que
  exista credencial estándar.

**Puerta:** contrato de NeoServer congelado para la versión soportada; suite de errores/latencia/
reintentos en verde; dos consumidores potenciales validan el cliente; ninguna dependencia
obligatoria de NeoServer en otros módulos.

## F4 — Adaptadores y casos especiales (0.4.0)

**Objetivo:** facilitar la adopción en otros lenguajes y evaluar sync/eventos solo con datos
reales.

**Condiciones y alcance:**
- Adaptador TypeScript delgado (cliente API/errores/OIDC público si el caso de uso lo exige) solo
  cuando una consola/SPA real lo necesite; el patrón preferido para confidenciales sigue siendo
  BFF en el backend.
- Adaptador Kotlin/Android solo cuando NeoLists u otra app Android lo necesite; puede apoyarse en
  Custom Tabs/AppAuth y el almacén Tink/Keystore del host, ejecutando los mismos fixtures.
- Publicar los fixtures/conformance y guía de implementación de adaptadores.
- Sync/eventos: no se implementan por defecto. Solo se inicia un spike si hay al menos dos
  consumidores reales con el mismo protocolo; el resultado exige ADR y puerta propia (no se
  incluye en F4 por inercia).

**Puerta:** los adaptadores pasan los mismos vectores de conformidad que Rust; no duplican
criptografía de protocolo sin justificación revisada; documentación de diferencias y plan de
mantenimiento.

## F5 — Estabilización 1.0.0

**Objetivo:** API estable y adopción consolidada en el ecosistema.

**Alcance:**
- Congelar API pública, política de deprecación y matriz de compatibilidad.
- Migrar los consumidores objetivo (NeoHub, NeoDNS, NeoStore y, si aplica, NeoLists) y eliminar
  sus copias duplicadas de OIDC/criptografía/cookies cuando aporte valor.
- `cargo semver-checks`, documentación completa, ejemplos por caso de uso, guía de migración.
- Auditoría de seguridad externa o revisión formal del ecosistema.

**Puerta:** al menos dos aplicaciones en producción usando la misma versión estable sin parches
locales de seguridad; sin vulnerabilidades críticas/altas abiertas; procesos de release y
soporte documentados; el SDK no se ha convertido en dependencia de runtime de aplicaciones que no
lo necesitan (NeoReader sigue autónomo).

## Fuera del roadmap hasta nuevo ADR

- Motor de sincronización genérico, CRDT, outbox global o resolución de conflictos.
- Bus de eventos, webhooks firmados, broker o cola.
- Proveedor de identidad, MFA, recuperación de contraseñas, usuarios/roles/organizaciones.
- Gateway/proxy entre aplicaciones.
- Framework de UI o componentes visuales (NeoUI).
- Autenticación máquina-a-máquina simulada mientras NeoID no la ofrezca.
