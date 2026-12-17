# Módulos, fronteras y dependencias

## Regla de arquitectura

Las dependencias solo pueden apuntar hacia abajo en esta tabla:

```text
neosdk (fachada)
 ├── neosdk-neoid ──► neosdk-oidc ──► neosdk-http ──► neosdk-core
 ├── neosdk-session ──────────────────────────────────► neosdk-core
 ├── neosdk-neoserver ──► neosdk-http ────────────────► neosdk-core
 └── neosdk-core
```

- `neosdk-core` no depende de `reqwest`, `axum`, `sqlx` ni de ningún otro crate `neosdk-*`.
- `neosdk-oidc` no conoce NeoID ni NeoServer; recibe issuer, client_id, redirect, scopes y
  organización como configuración.
- `neosdk-neoid` no accede a base de datos, no escribe cookies y no conoce handlers HTTP.
- `neosdk-session` no impone un motor SQL; solo primitivas y helpers testeables.
- `neosdk-neoserver` no depende de `neosdk-neoid`; acepta cualquier fuente de bearer token.
- La fachada `neosdk` no añade lógica: reexporta y organiza features.

La lista se verifica con `cargo xtask check-arch` contra `docs/architecture/modules.toml`.
`neosdk-core`, `http`, `oidc`, `neoid`, `session`, `neoserver` y la fachada están implementados
(F1–F3) y la allowlist de `docs/architecture/modules.toml` los incluye; la posición de
`neosdk-neoserver` es la del diagrama anterior.

## Responsabilidad de cada crate propuesto

### `neosdk-core`

- `Error` base y taxonomía de errores de dominio de integración.
- `SecretString` sin `Display`, con `Debug` redactado (`SecretString(***)`), zeroize al caer y
  extracción explícita `expose_secret()`.
- Versión del SDK (`SDK_VERSION`/`user_agent`); `Capability` vive en `neosdk-neoserver`.
- Tipos de organización/principal genéricos si se demuestra que dos módulos los comparten
  (`OrganizationId`, `Subject`, `PermissionSet`, `Assurance`).
- Validación común de URLs (HTTPS obligatorio, loopback solo permitido en desarrollo explícito,
  sin query/fragmento en issuer, sin credenciales embebidas).
- Criptografía de utilidad con dependencias mantenidas: generación aleatoria CSPRNG, hash SHA-256,
  comparación en tiempo constante, cifrado autenticado AES-256-GCM con HKDF-SHA-256 y AAD (si no se
  separa en un crate propio en F1).
- **No incluye**: cliente HTTP, JWT/OIDC, cookies, SQL, logging global, tipos de negocio.

### `neosdk-http`

- Construcción de `reqwest::Client` con `rustls`, verificación TLS estricta, política de
  redirecciones explícita (por defecto ninguna en flujos OIDC), timeout de conexión/global,
  `User-Agent` con nombre y versión del consumidor + versión del SDK.
- CA adicional explícita (`ca_cert_pem`) para CA interna del homelab; nunca
  `danger_accept_invalid_certs` ni TLS inseguro.
- Límite de tamaño de respuesta (por defecto conservador, configurable por llamada) y tiempo.
- Cabeceras de correlación (`X-Request-Id`/`traceparent` si el host lo aporta) sin inicializar
  subscriber ni registrar cabeceras sensibles.
- Reintentos acotados con backoff y jitter **solo** para operaciones idempotentes y errores
  transitorios; nunca reintenta canje de código, refresh, login ni mutaciones no idempotentes.
- Parseo de `application/problem+json` (RFC 9457) a error tipado sin volcar cuerpos completos.
- **No incluye**: lógica de negocio de endpoints, autorización, proxy, proxy de entorno
  inesperado (configurable y documentado).

### `neosdk-oidc`

- Cliente OIDC/OAuth 2.0 para Authorization Code + PKCE S256.
- `authorization_url` con `state`, `nonce` y `code_verifier` generados por CSPRNG; el llamante
  decide dónde guardarlos.
- Canje de código en dos modos:
  - `client_secret_basic` / `client_secret_post` para clientes confidenciales de servidor.
  - cliente público sin secreto (`token_endpoint_auth_method=none`) con `code_verifier`, útil para
    backend que canjea el código de una app nativa (NeoLists) o apps SPA si se aprueba.
- Discovery opcional o endpoints explícitos; validación de que `issuer` coincide exactamente.
- Caché JWKS por proceso con TTL y refresco forzado ante `kid` desconocido; rechazo de `alg`
  distinto de RS256, `iss`/`aud` incorrectos, `exp`/`iat` fuera de skew y `nonce` incorrecto.
- `validate_id_token` separado para backends que reciben el `id_token` de otro componente o
  validan sin canjear (con `nonce` esperado por el llamante).
- Refresh con rotación, detección de fallo/reutilización y devolución de error tipado; no persiste
  tokens.
- UserInfo, revocación RFC 7009 y URL de `end_session_endpoint`.
- **No incluye**: persistencia, cookies, sesiones de aplicación, multi-tenant, permisos de
  negocio, selección de proveedor.

### `neosdk-neoid`

- Perfil de NeoID sobre `neosdk-oidc`:
  - Configuración validada de issuer, `client_id`, redirect URI, post-logout URI, scopes base
    (`openid profile email`, más `offline_access` por defecto en confidenciales o con
    `with_offline_access(true)`) y scopes de permisos de aplicación con formato `<app>.*`.
  - `neoid_organization` como pista de autorización; `organization_id` estable como fuente de
    verdad cuando se conoce (como hace NeoDNS).
  - Claims normalizados: `sub`, `org`, `org_id`, `permissions`, `aal`, `amr`, `auth_time`, `sid`,
    `name`, `email`, y reglas de revalidación (cambio de `sub`/`org`/`org_id` revoca sesión local
    en el host).
  - Helpers de autorización genéricos: `has_permission`, `require_permission`,
    `ensure_organization`; el catálogo de permisos siempre pertenece a la aplicación.
  - URL de logout y revocación con `id_token_hint`/`post_logout_redirect_uri`.
  - `client_credentials` como error `Unsupported` explícito, no simulación; introspección,
    device code o implicit no se implementan y discovery rechaza respuestas/grant types no
    soportados.
- **No incluye**: crear aplicaciones/clientes, roles, usuarios, contraseñas, MFA, tablas de
  sesión, login local (NeoLists conserva su `IdentityProvider` local), avatares (solo si dos
  consumidores lo justifican; NeoLists hoy tiene su propia descarga segura).

### `neosdk-session` (implementado en 0.2.0)

- Generación de tokens opacos (256 bits base64url), hash SHA-256 para almacenar, token CSRF y
  cookies `__Host-<app>_session`/`__Host-<app>_csrf` en producción con `Secure`, `SameSite=Lax` y
  atributos de borrado mediante `SessionCookieConfig`; solo la cookie de sesión lleva `HttpOnly`
  (la CSRF es legible por JS para el doble envío).
- Validación de `Origin` estricta, doble envío de CSRF, `cookie_value` y `CSRF_HEADER`.
- Cifrado de secretos delegado en `TokenCipher` de `neosdk-core` (AES-256-GCM + HKDF-SHA-256 +
  AAD ligado a fila/identificador, formato versionado); el host gestiona la rotación de clave.
- La expiración idle/absoluta, la rotación al login y el almacén son responsabilidad del host.
- **No incluye**: esquema SQL, migraciones, pool de base de datos, store de sesión obligatorio,
  cookies de negocio, JWT propios de la app (NeoLists), HMAC de sesión de NeoStore.

### `neosdk-neoserver` (implementado en F3, feature `neoserver`)

- Cliente sobre `neosdk-http` para la API versionada de NeoServer: `NeoServerConfig`,
  `NeoServerClient`, `ServerCapabilities`, `PageRequest`/`CursorPage`, `NeoServerRequest` con
  ETag/If-Match/Idempotency-Key y `AuthSource`/`BearerTokenSource`.
- Configuración de `base_url`, timeout, reintentos, versión de contrato y bearer token opcional
  (trait/closure del host).
- Detección de versión/capacidades del servidor; errores tipados por `problem+json`; paginación
  por cursor; `ETag`/`If-Match` helpers; `Retry-After` para 429/503.
- **No incluye** en F1–F3: motor de sync, outbox, resolución de conflictos, WebSocket/SSE como
  fuente de verdad, bus de eventos, webhooks firmados. Solo se añadirá un módulo de sync/eventos
  si dos consumidores reales lo exigen con ADR (ver `docs/integrations/neoserver.md`).

### `neosdk` (fachada)

- Reexporta los tipos públicos estables y aplica features:
  - `neoid` (por defecto): `neosdk-core` + `neosdk-http` + `neosdk-oidc` + `neosdk-neoid`.
  - `session` (opt-in): `neosdk-session` (usada por NeoHub en el piloto F2).
  - `neoserver` (opt-in, implementado en F3): `neosdk-neoserver` (incluye `http`).
  - `rustls`/CA interna ya en `neosdk-http`; no hay feature de TLS inseguro.
- `default-features = false` permite usar solo `neoid` o solo `http` si el consumidor lo
  necesita; la documentación recomienda la combinación mínima.

## Criterios de extracción (evitar abstracciones prematuras)

Una funcionalidad solo se incorpora al SDK si cumple uno de estos:

1. La usan al menos **dos consumidores reales** con el mismo contrato (por ejemplo OIDC en
   NeoHub, NeoDNS, NeoStore y NeoLists).
2. Es una primitiva de seguridad aislada y testeable que evita duplicar criptografía (cifrado de
   tokens, comparación constante, PKCE, cookies/CSRF).
3. Es necesaria para la interoperabilidad con un contrato externo (parseo `problem+json`, OIDC,
   capability negotiation de NeoServer).

No se incorpora:

- Una utilidad que solo usa una aplicación (p. ej. el sync de NeoLists, el catálogo de NeoStore,
  los avatares de NeoLists, el almacén `hub_sessions` de NeoHub).
- Un wrapper que solo cambia nombres de una librería externa.
- Un trait con una única implementación sin un segundo consumidor previsto.
- Una capa de abstracción sobre NeoUI, React, Compose o SQL.

## Matriz de consumo prevista

| Capacidad | NeoHub | NeoDNS | NeoStore | NeoLists | Futuras apps |
|---|---|---|---|---|---|
| `neosdk-oidc` genérico | Sí | Sí | Sí (NeoID y GitHub OIDC) | Sí (cliente público/backend) | Sí |
| `neosdk-neoid` | Sí | Sí | Sí | Opcional | Sí |
| `neosdk-session` | Sí | Sí | Parcial (CSRF/cifrado; su cookie/HMAC es propia) | No (JWT propio + Tink/Keystore) | Si aplica |
| `neosdk-http` | Sí | Sí | Sí | Sí | Sí |
| `neosdk-neoserver` | Sí (H7, validación) | Sí (validación) | Futuro si aplica | No ahora (sync propio) | Solo si usan NeoServer |
| Sync/offline/eventos | No (H7 diferido) | No | No | No (ya resuelto en dominio) | Solo con caso de uso y ADR |
| UI | NeoUI | NeoUI | NeoUI/Astro | Material 3/Compose | NeoUI o nativa |
