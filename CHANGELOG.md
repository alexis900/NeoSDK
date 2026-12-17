# Changelog

Todos los cambios relevantes de NeoSDK se documentan aquí. El formato sigue
[Keep a Changelog](https://keepachangelog.com/es-ES/1.1.0/) y el versionado semántico.

## [Unreleased]

### Tests

- Integración TLS con CA raíz personalizada válida y rechazo de certificado no confiable sin
  reintentos (`neosdk-http`).

## [0.3.1] - 2026-12-17

Auditoría de seguridad y corrección completa de hallazgos, incluidos los menores.

### Added

- Single-flight real por refresh token en `OidcClient::refresh_with_claims` (una sola petición
  concurrente al token endpoint y resultado compartido).
- `NeoIdConfig::with_offline_access(bool)` para no solicitar `offline_access` por defecto en
  clientes públicos/nativos; validación de permisos `<app>.*`.
- `HttpRequest::raw_status` y `HttpResponse::error_for_status` para inspeccionar cabeceras de
  respuestas no exitosas antes de mapearlas; `NeoServer` valida la versión de API también en
  errores.
- Tests negativos y fixtures adicionales: `nonce` ausente, `sub` vacío, `aud` múltiple/`azp`,
  `nbf` futuro, `jku`, redirects con comodín/esquemas activos, `304`, `Retry-After` HTTP-date y
  excesivo, timeout total, TLS inválido sin reintento, `problem+json` incoherente, cabeceras,
  cookies duplicadas, refresh concurrente, cursor inválido, traversal percent-encoded, bearer
  malformado y versión errónea en errores.
- Workflow de release para tags `vX.Y.Z` y comprobaciones de features mínimas/documentación con
  todas las features en CI; acciones fijadas por SHA y `persist-credentials: false`.

### Changed

- F2 cerrado con NeoDNS como segundo consumidor: `neodns-auth` migrado a `neosdk::neoid` +
  `neosdk::session` (sin `openidconnect` ni AES-GCM propio, manteniendo su API pública).
- `neosdk-http`: timeout global real sobre todos los intentos y esperas, `.no_proxy()` por defecto,
  CA PEM validada al construir, fallos TLS clasificados como `Tls` y no reintentados, `304`
  devuelto como respuesta, `problem+json` insensible a mayúsculas/parámetros con estado HTTP real,
  `Retry-After` con fecha HTTP y techo de 60 s (sin reintentar si el servidor pide más), jitter
  acotado incluso en el techo, cabeceras y bearer/basic validados, y dependencias no usadas
  eliminadas.
- `neosdk-core`: esquemas nativos peligrosos y comodines rechazados en redirects; `parse_issuer`
  conserva rutas; `SecretString`/`constant_time_eq` en tiempo constante; zeroización de clave
  derivada y plaintext; `ProblemDetails` con valores por defecto RFC y `Debug` redactado;
  `Profile`/`IdTokenClaims` con `Debug` sin PII.
- `neosdk-oidc`: `nonce` obligatorio en autorización aunque el host pase `None` y comparado en
  tiempo constante; en refresh se rechaza un `nonce` inesperado si no hay `expected_nonce`;
  `redirect_uri` exacto en canje; JWKS con refresco único por ventana, sin carreras ni bloqueo de
  lecturas durante I/O, cooldown tras fallo, rechazo de `kid` duplicado, RSA <2048 bits y
  `key_ops` incompatible y cooldown de fallos; `nbf` deserializado y validado,
  `azp`/`sub`/cabeceras JWT/tamaño del ID token; single-flight con contador de participantes que
  no se rompe si se cancela un seguidor; `client_id` sin `:`; `Debug` de
  configuración sin valores de parámetros extra; discovery sin doble barra con issuer de ruta;
  errores del proveedor saneados sin `ProblemDetails` ni `error_description`; taxonomía de
  refresh coherente (`TokenRejected`/`Transport`).
- `neosdk-neoid`: assurance solo desde el ID token validado (`identity_from_userinfo` devuelve
  assurance neutra y sin `sid`), `aal`/`auth_time`/slug validados y pareja `org`/`org_id`
  coherente; UserInfo no eleva assurance; `email` y `email_verified` se toman como pareja
  coherente de una sola fuente; `offline_access` por defecto solo en confidenciales y activable
  en públicos con `with_offline_access(true)`.
- `neosdk-session`: CSRF comparado en tiempo constante, cookies estrictamente RFC 6265,
  `cookie_value` fail-closed ante duplicados/comillas y `Origin: null` rechazado.
- Fachada `neosdk`: `neoid` activa también la feature `http` (`neosdk::http` disponible por
  defecto); dependencias Tokio reducidas a `time`/`sync` en librerías y `rt/macros/net` solo en
  tests, ejemplos y conformance; `deny.toml` sin licencias no usadas.
- `neosdk-neoserver`: versión de API comprobada en errores y negociación de
  `supported_versions` corregida, caché invalidada solo tras fallo de negociación/protocolo
  (no en errores transitorios), cabeceras
  reservadas ampliadas, bearer (incluido relleno `=` solo) y rutas con traversal percent-encoded
  simple o doble rechazados, `next_cursor` validado, límites del servidor aplicados y
  capabilities sin duplicados/controles.
- Ejemplos sin impresión de secretos, loopback explícito por entorno y límite/versión correctos;
  `xtask check-arch` inspecciona todas las tablas de dependencias; conformance rechaza directorios
  de fixtures inválidos; CI/release usan `--locked`, acciones fijadas por SHA y verificación de
  tag/versión/ascendencia con notas extraídas del CHANGELOG.
- Documentación y estado del repositorio alineados con la API real (sin reloj inyectable,
  `expires_at`, `SecretCipher`, `tracing` ni promesas de vida/expiración del SDK; single-flight y
  JWKS implementados; `supported_versions` y `non_exhaustive` precisados; tag de consumidores
  `v0.3.1`).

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
