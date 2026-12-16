# Changelog

Todos los cambios relevantes de NeoSDK se documentan aquí. El formato sigue
[Keep a Changelog](https://keepachangelog.com/es-ES/1.1.0/) y el versionado semántico.

## [Unreleased]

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
