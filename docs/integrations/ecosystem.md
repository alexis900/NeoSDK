# Revisión del ecosistema y duplicación actual

Revisión estática de los repositorios locales a 2026-12-16 para justificar qué entra en NeoSDK.
No se ha modificado ninguno de ellos.

## NeoHub

- **Stack:** Rust (Axum, SQLx, PostgreSQL), consola React/TypeScript con NeoUI.
- **Identidad actual:** `neohub-identity` (implementado en la fase H1) con cliente OIDC manual
  sobre `reqwest`/`jsonwebtoken`: PKCE S256, `state`/`nonce`, JWKS con caché y refresco por
  `kid`, validación RS256 de ID token, UserInfo, refresh rotatorio, sesiones opacas con tokens
  cifrados AES-256-GCM/HKDF y AAD por fila, CSRF de doble envío y logout RP-initiated.
- **Permisos:** `neohub.*` calculados por NeoID; el guard comprueba permisos y ámbito de
  organización desde la sesión.
- **Reutilizable:** cliente OIDC/NeoID, cifrado de tokens, cookies/CSRF, utilidades HTTP y
  taxonomía de errores. Su almacén SQL concreto (`hub_sessions`, `login_requests`) es de NeoHub.
- **Necesidad futura:** cliente de NeoServer/servicios y eventos (H7 diferido).

## NeoDNS

- **Stack:** Rust (Axum, SQLx), web de consola.
- **Identidad actual:** `neodns-auth` usa la crate `openidconnect` para discovery, PKCE, canje,
  refresh y validación de ID token; sesiones opacas con tokens cifrados, UserInfo, sesión
  deslizante/absoluta, CSRF y login con `neoid_organization`.
- **Detalles valiosos para el contrato común:** fija `organization_id` estable como fuente de
  verdad frente al slug (que es solo pista de autorización); distingue permisos `neodns.*`;
  incluye `SecretCipher` propio y manejo de errores OIDC con mensajes descriptivos.
- **Reutilizable:** todo el protocolo OIDC/NeoID, cifrado de secretos, cookies y CSRF. Su
  autorización de recursos DNS, sus tablas y su agente Bind son de NeoDNS.
- **Observación:** una parte del código de sesión y cifrado es paralela a la de NeoStore y
  NeoHub, con formatos de cifrado y políticas de cookie distintas.

## NeoStore

- **Stack:** backend Rust (Axum, SQLx, PostgreSQL), web Astro/TypeScript, cliente Android
  Kotlin diseñado pero no implementado.
- **Identidad actual:** `neostore-auth` tiene un cliente OIDC manual con `reqwest` y
  `jsonwebtoken` (no usa discovery; rutas construidas desde `issuer`, `client_secret_post`, sin
  PKCE visible en el cliente, validación de ID token con JWKS y `nonce`), además de un verificador
  OIDC de GitHub para CI. Mantiene usuarios locales, roles propios mapeados desde roles de NeoID,
  sesiones con `id_token` cifrado, CSRF por HMAC y API tokens.
- **Reutilizable:** primitivas OIDC genéricas (incluido permitir otro proveedor OIDC como GitHub
  sin mezclarlo con NeoID), JWKS, validación de tokens, sesiones/CSRF y HTTP. Su catálogo, sus
  usuarios/roles locales y su modelo de API tokens son dominio de NeoStore.
- **Observación de seguridad para el contrato común:** expone `insecure_tls` como opción de
  configuración. NeoSDK no debe ofrecer TLS inseguro; como máximo permitirá HTTP loopback
  explícito en desarrollo y HTTPS obligatorio en el resto.
- **Cliente Android:** Kotlin/Compose con Room y OkHttp; el catálogo no requiere NeoID ni API
  para funcionar (consume el repositorio F-Droid). Un futuro adaptador Kotlin solo se justifica
  si el cliente necesita login/servicios Neo; no debe obligar a introducir el SDK en toda la app.

## NeoLists

- **Stack:** backend Rust (Axum, SQLx, PostgreSQL) y app Android nativa Kotlin/Compose con Room,
  Hilt, DataStore y Tink/Keystore; sin código compartido entre ambos, contrato REST documentado y
  probado en los dos lados.
- **Identidad actual:** identidad local primero (email + Argon2id, JWT HS256 propio con cuenta y
  dispositivo comprobados en cada petición, refresh token opaco con rotación y detección de
  reutilización). NeoID es opcional detrás de un puerto `IdentityProvider`: la app Android ejecuta
  Authorization Code + PKCE en Custom Tab con redirect loopback; el backend canjea el código y
  valida el ID token por JWKS (issuer, audience, nonce, RS256), enlaza `(issuer, sub)` y guarda el
  `id_token` solo para el logout upstream. Los tokens de NeoID no prolongan la sesión local.
- **Sincronización:** offline-first real: outbox transaccional en Room, ledger de idempotencia,
  `server_seq` monotónico, delta pull con tombstones y reglas de conflicto explícitas. El
  servidor es la autoridad de orden; el reloj del cliente no ordena escrituras.
- **Seguridad específica:** Android guarda tokens con Tink + Android Keystore sobre DataStore;
  permite añadir una CA interna explícita (`ca_cert_pem`) y tiene un flag `insecure_tls` en
  configuración (deuda a no reproducir en el SDK); los avatares de NeoID se descargan con
  allowlist de origen, límite de tamaño y comprobación de tipo/magic bytes.
- **Reutilizable:** el flujo OIDC público (PKCE, redirect loopback/custom scheme, canje sin
  secreto), validación de ID token con `nonce` externo, cliente HTTP con CA interna explícita y
  redacción de errores. Su identidad local, sus sesiones/JWT, su sync y su almacenamiento Android
  son dominio de NeoLists.
- **Consecuencia de diseño:** NeoSDK no puede asumir que NeoID es el único proveedor ni que todas
  las apps tienen sesión de servidor con cookie; debe soportar clientes públicos nativos y
  backends que canjean códigos con `code_verifier` sin `client_secret`, y no debe absorber el
  motor de sincronización offline.

## NeoReader

- **Stack:** Rust standalone para Kindle. Sin backend, NeoID, NeoServer ni sincronización.
- **Consecuencia:** NeoSDK no debe convertirse en dependencia de NeoReader ni arrastrar runtime
  pesado a dispositivos con recursos limitados. Si en el futuro necesita sync opcional, se
  evalúa un módulo mínimo y feature-gated con presupuesto de tamaño y memoria.

## Duplicación concreta detectada

| Pieza | NeoHub | NeoDNS | NeoStore | NeoLists |
|---|---|---|---|---|
| Cliente OIDC | Manual (`reqwest` + `jsonwebtoken`) | `openidconnect` + discovery | Manual (`reqwest` + `jsonwebtoken`) | Manual (`reqwest` + `jsonwebtoken`), opcional |
| PKCE/`state`/`nonce` | Propio | `openidconnect` | Propio/limitado | App Android genera, backend canjea/valida |
| JWKS | Caché propia con refresco por `kid` | Gestión de `openidconnect` | Caché propia | Caché propia |
| Cifrado de tokens/secretos | AES-256-GCM + HKDF + AAD por fila | `SecretCipher` propio | AES-256-GCM con prefijo v1 y clave derivada SHA-256 | `id_token` en claro en PostgreSQL; tokens locales en Tink/Keystore |
| Sesión/CSRF | Cookie opaca + hash + CSRF doble envío | Cookie opaca + hash + CSRF | Cookie HMAC + hash + CSRF HMAC | JWT propio + refresh rotatorio por dispositivo; sin cookie de sesión |
| Logout/revocación | Refresh revoke + `end_session_endpoint` | Endpoint de logout | ID token guardado; sin flujo equivalente completo | Revoca dispositivo local + intento de logout upstream |
| Cliente HTTP/errores | `problem+json` propio | `AuthError` propio | `AuthError`/`ApiError` propios | `NeoIdError`/`AuthError` propios |
| Permisos | `neohub.*` | `neodns.*` | Roles `neostore-*` mapeados a RBAC local | Roles de workspace propios; NeoID no aporta permisos |
| Sync/offline | No (H7 diferido) | No | No | Outbox + delta `server_seq` propio |

## Conclusión de la revisión

La intersección real y valiosa es el **protocolo y sus primitivas de seguridad**, no el dominio.
NeoSDK debe empezar por `neoid`/OIDC (incluidos clientes públicos nativos y verificación de tokens
desde backend), criptografía de secretos, cookies/CSRF y HTTP/errores, y dejar fuera modelos de
usuarios, roles, catálogos, sesiones persistidas, JWT propios, sincronización offline y APIs de
negocio. La revisión de NeoLists confirma además que el SDK no puede exigir NeoID ni una sesión de
servidor con cookie para ser útil.

La adopción debe ser incremental: primero un piloto (NeoHub o NeoDNS) que valide la API pública
contra su implementación actual y sus tests; después el segundo consumidor demuestra que la
abstracción es real antes de ampliar módulos.
