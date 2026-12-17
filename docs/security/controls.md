# Controles de seguridad

Controles exigibles a la implementación del SDK y a las integraciones que lo usan. Un cambio en
esta tabla requiere ADR y revisión de seguridad.

## TLS y HTTP

| Control | Valor |
|---|---|
| Verificación TLS | Activada siempre con `rustls`; no existe opción de desactivarla |
| CA interna | Solo certificado PEM raíz añadido explícitamente (`additional_root_ca_pem`) |
| Esquema | HTTPS obligatorio para issuer, token, userinfo, JWKS, revocación, logout y NeoServer |
| Desarrollo | HTTP loopback (`127.0.0.1`/`localhost`/`::1`) permitido solo con configuración explícita (`allow_loopback_http`) |
| Redirect nativo | HTTP loopback o esquema privado solo si el cliente los habilita explícitamente (`allow_loopback_redirect`/`allow_custom_scheme_redirect`) y están registrados en NeoID; nunca comodines ni fragmentos |
| Redirecciones HTTP | Ninguna por defecto en flujos OIDC; explícitas y validadas si una API las necesita |
| Timeouts | Conexión y global configurados con valores finitos y conservadores; por defecto ≤10 s |
| Límite de respuesta | Máximo por llamada (por defecto 1 MiB para OIDC, 2 MiB para API; configurable con techo) |
| Reintentos | Solo idempotentes, máximo 2 por defecto, backoff con jitter; nunca canje/refresh/login/mutaciones no idempotentes sin `Idempotency-Key`/marca explícita |
| NeoServer | HTTPS obligatorio (loopback explícito solo en desarrollo), versión de contrato fail-closed, capabilities validadas, 2 MiB por defecto, `Retry-After` respetado y sin reintentar mutaciones no idempotentes |
| Auth NeoServer | Bearer delegado del host (`BearerTokenSource`) sin almacenar ni registrar el token; `client_credentials` devuelve `Unsupported` mientras NeoID no ofrezca credencial estándar |
| Cabeceras sensibles | `Authorization`, `Cookie`, `Set-Cookie`, tokens y códigos nunca se registran |
| Proxy | Respeto explícito y documentado; sin proxy de entorno inesperado en flujos sensibles |

## OIDC / OAuth 2.0

| Control | Valor |
|---|---|
| Flujo | Authorization Code + PKCE S256 obligatorio |
| Cliente | Confidencial (`client_secret_basic` preferido) o público sin secreto; nunca secreto embebido en app móvil/JS |
| `state` | ≥256 bits CSPRNG, de un solo uso, TTL ≤10 min en el host |
| `nonce` | ≥256 bits CSPRNG, exacto en ID token de autorización; si llega en refresh debe coincidir |
| `code_verifier` | ≥256 bits base64url; se guarda solo en el host (cifrado si es servidor) |
| ID token | `alg=RS256`, `kid` de JWKS del issuer, `iss` exacto, `aud` incluye `client_id`, `exp`/`iat` skew ≤60 s, `sub`/`nonce` requeridos |
| JWKS | Caché con TTL, refresco único ante `kid` desconocido, rechazo de claves no RSA/sig o `alg` distinto; ignorar `jku`/`x5u` |
| Refresh | Rotación en cada uso; error o reutilización revoca sesión local; single-flight para concurrencia |
| UserInfo | Revalidación según política del host; `sub`/`org`/`org_id` distintos revocan sesión; 401 revoca |
| Revocación | Refresh con autenticación de cliente en `/oauth2/revoke`; logout local siempre, aunque el proveedor falle |
| Errores al cliente | Códigos y descripciones genéricas; no reflejar `error_description` completo del OP ni tokens/códigos |
| Capacidades no soportadas | `client_credentials` devuelve `Unsupported` explícito; introspección, device code e implicit no se implementan y discovery rechaza response types/grant types no soportados |

## Sesión de aplicación (primitivas `neosdk-session`)

| Control | Valor |
|---|---|
| Token de sesión | 256 bits CSPRNG base64url; se envía solo al navegador; hash SHA-256 en el almacén del host |
| Cookie producción | `__Host-` + `HttpOnly` + `Secure` + `SameSite=Lax` + `Path=/` sin `Domain` |
| Cookie desarrollo | Nombre alternativo sin `Secure` solo si el host lo configura explícitamente |
| CSRF | Doble envío (cookie + cabecera) comparado en tiempo constante y ligado a la sesión; `Origin` exacto en mutaciones |
| Vida | Idle/absoluta y rotación al login son política del host; el SDK aporta tokens, hash, cookies y CSRF |
| Cifrado de secretos | AES-256-GCM con clave derivada HKDF-SHA-256, nonce aleatorio y AAD ligado a fila/identificador; formato versionado |
| Almacén | El host posee tablas/esquema; el SDK no las crea ni las comparte |
| Logout | Borrado de cookies con mismo path/atributos, revocación local y best-effort upstream |

## Secretos y configuración

| Control | Valor |
|---|---|
| Representación | `SecretString` sin `Display`, `Debug` redactado y zeroize; acceso explícito con `expose_secret()` |
| Origen | Gestor de secretos/variables/`_FILE` gestionados por el host; `NeoSDK` no los escribe en disco |
| Validación | Fallo rápido de issuer, URLs, scopes, combinación público/confidencial y master key mínima (≥32 bytes) |
| Rotación | El host rota secretos/CA claves; helper de formato versionado para recifrar; no hay claves fijas |
| Repositorio | `.env`, `*.key`, `*.pem` reales, certificados y tokens fuera de Git; fixtures usan claves de prueba obviamente ficticias |
| Logs/errores | Redacción centralizada y tests que comprueban que tokens/secretos no aparecen en `Debug` ni errores |

## Dependencias y cadena de suministro

| Control | Valor |
|---|---|
| Rust | `unsafe_code = "forbid"`, lints `clippy::all` con `-D warnings`, `missing_docs` |
| Dependencias | Mínimas, mantenidas y con licencia compatible Apache-2.0; revisión en PR de nuevas dependencias |
| Auditoría | `cargo deny check` en CI (avisos, bans, licencias, fuentes); lockfile versionado |
| Releases | Solo desde CI sobre tag `vX.Y.Z`; permisos mínimos, acciones fijadas por SHA, sin secretos en logs |
| Documentación | `cargo doc` sin warnings; ejemplos compilados en CI cuando existan |
| Vulnerabilidades | Reporte privado según `SECURITY.md`; política de parcheo documentada |

## Pruebas de seguridad obligatorias

- Suite negativa OIDC contra OP simulado: `state` ausente/reutilizado, `nonce` incorrecto, `aud`
  incorrecto, `iss` incorrecto, firma inválida, `alg` distinto, `kid` desconocido, expirado, refresh
  reutilizado, token revocado, cambio de `sub`/`org`, organización incorrecta.
- CSRF: mutación sin `Origin`, con `Origin` incorrecto, sin cabecera CSRF, cookie/header
  distintos, cookie de otra sesión.
- Configuración: HTTP no loopback rechazado, HTTPS con CA válida, TLS inválido rechazado,
  redirect con fragmento/comodín rechazado, secreto público inesperado rechazado.
- NeoServer: servidor simulado con `problem+json`, versión/capabilities incompatibles, cursor
  opaco, ETag/If-Match, 429/`Retry-After`, timeout, reintentos solo en `GET`/`HEAD` o mutaciones
  explícitamente idempotentes, token ausente fail-closed y `client_credentials` `Unsupported`.
- Fugas: `Debug` de secretos, errores de red/token y logs no contienen tokens, códigos,
  cookies ni cuerpos completos.
- Conformidad: los mismos fixtures neutrales se ejecutan en Rust y futuros adaptadores.

## Privacidad

- Minimizar claims almacenados; nombre/email solo si el producto los necesita para la cuenta.
- Registros con `sub`/`org_id` o IDs internos; no emails, tokens, prompts ni contenido de usuario.
- Retención y borrado de sesiones/datos son del host; el SDK no crea copias persistentes.
