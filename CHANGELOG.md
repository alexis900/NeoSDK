# Changelog

Todos los cambios relevantes de NeoSDK se documentan aquí. El formato sigue
[Keep a Changelog](https://keepachangelog.com/es-ES/1.1.0/) y el versionado semántico.

## [Unreleased]

### Changed

- F2 cerrado con NeoDNS como segundo consumidor: `neodns-auth` migrado a `neosdk::neoid` +
  `neosdk::session` `0.3.0` (sin `openidconnect` ni AES-GCM propio, manteniendo su API pública).
  Documentados el presupuesto de dependencias y las diferencias de almacenamiento/cookies.

## [0.3.0] - 2026-12-17

F3 — cliente NeoServer opcional validado por dos consumidores (NeoHub H7 y NeoDNS).

### Added

- Crate `neosdk-neoserver`: `NeoServerConfig`/`NeoServerClient` con URL base validada, versión de
  contrato (`X-NeoServer-Api-Version`), `ServerCapabilities::validate`, `supports`/cache de
  capacidades, `require_capability`, `AuthSource`/`BearerTokenSource` para token delegado del host
  y `client_credentials()` que falla explícitamente con `Unsupported`.
- Cliente de peticiones `NeoServerRequest`: consultas, cabeceras permitidas, correlación
  `X-Request-Id`, `If-Match`/`If-None-Match`, `Idempotency-Key`/marca explícita de idempotencia,
  cuerpo JSON, timeout/límite/retry por llamada y `NeoServerResponse` con `etag()`/`request_id()`.
- Paginación por cursor con `PageRequest` (límite acotado y cursor opaco) y `CursorPage<T>` con
  `next_cursor`/`has_next()`.
- `fixtures/http/neoserver.json`, extensión de `fixtures/http/cases.json` con reintentos
  idempotentes, comprobaciones en `neosdk-conformance` y ejemplo `example-neoserver-client`.
- Tests de integración contra servidor simulado: capacidades/versión, auth bearer y fail-closed,
  paginación, ETag/If-Match, `problem+json`, 401, 412, 429/`Retry-After`, timeout, reintentos solo
  en idempotentes y validación de entradas.
- Validación de dos consumidores potenciales contra el contrato v1: arneses
  `tools/neoserver-validation` en NeoHub (H7, `Secret` de `neohub-core`, feed de actividad con
  cursor/ack idempotente) y NeoDNS (`Zone` de `neodns-core`, listado/patch con ETag), ambos en
  verde contra servidores Axum simulados.

### Changed

- `neosdk-http`: `HttpRequest::idempotent(bool)` y `RetryPolicy::should_retry_with(..., idempotent)`
  permiten reintentos acotados en mutaciones marcadas explícitamente idempotentes o con
  `Idempotency-Key`; el comportamiento por defecto de `should_retry` no cambia.
- Fachada `neosdk`: feature opt-in `neoserver` (incluye `http`) y reexportación del módulo; el
  resto de features no dependen de NeoServer.
- Allowlist de módulos, documentación de arquitectura, integración NeoServer, API pública,
  controles de seguridad, ejemplos y ADR-0009 actualizados. Versión del workspace a `0.3.0`.

## [0.2.0] - 2026-12-17

F2 parcial — primitivas de sesión y piloto NeoHub.

### Added

- Crate `neosdk-session`: `new_session_material()` con tokens opacos de 256 bits y CSRF,
  `hash_token` SHA-256, `SessionCookieConfig` con nombres `__Host-<app>_session`/`_csrf` en
  producción y atributos `HttpOnly`/`Secure`/`SameSite=Lax`, cookies de borrado, `verify_origin`,
  `verify_csrf` de doble envío, `cookie_value` y `CSRF_HEADER`.
- Feature `session` en la fachada `neosdk`; reexportación de `TokenCipher`, `Principal`,
  `OrganizationId`, `PermissionSet`, `Assurance` y `Profile` en la raíz de la fachada.
- Tests unitarios de `neosdk-session` para atributos seguros, validación de valores y CSRF/Origin.

### Changed

- Versión del workspace a `0.2.0`; allowlist de módulos y documentación actualizadas.
- **NeoHub** migrado como piloto: `neohub-identity` consume `neosdk` (`neoid` + `session`) para
  discovery OIDC, autorización, canje, JWKS, validación de ID token, UserInfo, refresh,
  revocación, logout, cifrado de tokens, cookies y CSRF; se eliminan sus implementaciones
  duplicadas con `reqwest`/`jsonwebtoken`/AES-GCM/HKDF y sus tests se mantienen en verde.

## [0.1.0] - 2026-12-17

F1 — núcleo, OIDC y perfil NeoID. Primer release del workspace Rust; sin publicación en registros.

### Added

- Workspace Cargo 0.1.0 (edition 2024, Rust 1.90), lints estrictos (`unsafe` prohibido,
  `missing_docs`), `deny.toml`, `xtask check-arch` y `xtask check-lines` (máximo 600 líneas por
  fichero `.rs`).
- `neosdk-core`: taxonomía `SdkError`, validación de issuer/redirect/base URL con HTTPS
  obligatorio y loopback explícito, `SecretString` redactado con zeroize, `ProblemDetails`
  (RFC 9457), `TokenCipher` AES-256-GCM + HKDF-SHA-256 con AAD y formato versionado, tipos
  `Principal`/`OrganizationId`/`PermissionSet`/`Assurance`, versión y `User-Agent`.
- `neosdk-http`: cliente `reqwest` con `rustls`, sin TLS inseguro, CA interna PEM explícita, sin
  redirecciones, límite de respuesta, timeouts, correlación, reintentos acotados solo en métodos
  seguros, `Retry-After` y parseo de `problem+json`.
- `neosdk-oidc`: discovery validado, Authorization Code + PKCE S256, `state`/`nonce` CSPRNG,
  clientes confidenciales (`client_secret_basic` y `client_secret_post` legado) y públicos,
  JWKS con caché y refresco por `kid` desconocido, validación RS256/`iss`/`aud`/`exp`/`iat`/
  `nonce`, refresh rotatorio, UserInfo, revocación y `end_session_endpoint`.
- `neosdk-neoid`: configuración del perfil NeoID (`neoid_organization`, scopes de aplicación),
  normalización de claims/UserInfo, validación de `org_id` esperado, permisos, step-up y flujo
  público nativo (loopback/custom scheme).
- Fachada `neosdk` con features `neoid` (por defecto), `http` y modo sin features para huella
  mínima.
- Fixtures neutrales (`fixtures/oidc`, `fixtures/neoid`, `fixtures/http` y clave RSA de prueba),
  ejecutor `neosdk-conformance` y ejemplos `example-confidential-backend` y
  `example-public-native-backend`.
- Tests unitarios, de integración contra OP simulado (flujo confidencial, público, post, PKCE,
  nonce, JWKS rotado/desconocido, refresh, revocación, UserInfo), HTTP (reintentos, límites,
  `problem+json`, TLS/CA) y de seguridad negativa; CI en GitHub Actions.
- Regla de tamaño de ficheros de código (≤600 líneas) documentada y verificada en CI.

### Documentation

- Diseño fundacional F0: propósito, revisión de NeoHub/NeoDNS/NeoStore/NeoLists/NeoReader,
  arquitectura, módulos, contratos, integraciones NeoID/NeoServer, modelo de amenazas, controles,
  roadmap y ADRs 0001–0008.
