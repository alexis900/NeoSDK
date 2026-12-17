# Integración con NeoID

NeoID es la autoridad de identidad y autorización del ecosistema. NeoSDK **consume** su contrato
OIDC/OAuth 2.0; no replica su servidor, sus tablas ni sus decisiones.

Contrato de referencia actual: [NeoID OIDC profile](https://github.com/alexis900/NeoID/blob/main/docs/security/oidc-profile.md)
y [perfil NeoID observado en NeoHub](ecosystem.md). Este documento fija cómo lo
consume el SDK y qué queda explícitamente fuera hasta que NeoID evolucione.

## Identificación de aplicaciones

Cada aplicación se registra en NeoID con su `slug` inmutable y su cliente OAuth:

| Campo | Servidor/backend | App nativa |
|---|---|---|
| `client_id` | Público y estable (p. ej. `neohub`, `neodns`) | Público, puede ser compartido con la app |
| `client_type` | `confidential` cuando hay secreto en backend | `public` sin secreto |
| Autenticación en token endpoint | `client_secret_basic` (preferido) o `client_secret_post` legado | `none` + PKCE |
| PKCE | Obligatorio S256 | Obligatorio S256 |
| Redirect URI | Exacta: callback HTTPS del servicio | Loopback (`http://127.0.0.1:{puerto}/...`) o esquema privado registrado; nunca comodines |
| Post-logout URI | Exacta: raíz o ruta del servicio | La registrada por la app |
| Scopes | `openid profile email offline_access` por defecto + permisos de aplicación (formato `<app>.*`) | `openid profile email` (`offline_access` solo con `with_offline_access(true)`) |
| Organización | `neoid_organization` como pista; `org_id` estable como verdad | Igual |

NeoSDK valida la configuración al construir el cliente y falla rápido si `issuer`, `redirect_uri`,
client id, scopes o combinación público/confidencial son inválidos. Nunca escribe el secreto en
logs o `Debug`.

## Autenticación de usuarios

```mermaid
sequenceDiagram
  participant U as Usuario
  participant A as Aplicación
  participant S as neosdk-oidc/neoid
  participant I as NeoID

  A->>S: begin_authorization()
  S-->>A: url + state + nonce + pkce_verifier
  A-->>U: redirige con PKCE S256 y neoid_organization
  U->>I: autentica (password/MFA/passkey) y consiente si aplica
  I-->>A: callback code + state
  A->>S: exchange_code(code, verifier, nonce)
  S->>I: POST /oauth2/token (Basic o público)
  I-->>S: access_token, id_token, refresh_token, expires_in
  S->>S: valida ID token (RS256, JWKS, iss/aud/exp/iat/nonce)
  A->>S: userinfo(access_token)
  S->>I: GET /oauth2/userinfo (Bearer)
  I-->>S: sub, org, org_id, permissions, perfil
  S-->>A: identidad normalizada + tokens redactados
```

Puntos clave:

- `state` y `nonce` se generan con CSPRNG (32 bytes base64url) y el host los almacena de forma
  segura hasta el callback. El SDK devuelve el `pkce_verifier` al host y no lo persiste. La
  validación de `state` de un solo uso y su TTL son responsabilidad del host.
- El callback consume el estado de un solo uso; un estado ausente, expirado o reutilizado es error
  `Authentication` sin filtrar detalles.
- `iss` se compara exactamente con el `issuer` configurado; `aud` contiene `client_id`; la firma
  es RS256 con `kid` de JWKS. Un `kid` desconocido fuerza un único refresco de JWKS; se rechazan
  algoritmos distintos, `jku`/`x5u` y claves no válidas.
- El skew de reloj admitido es ≤60 s usando el reloj del sistema; no existe opción para
  desactivar la validación en producción.
- El canje de cliente público no envía `client_secret`; el de cliente confidencial usa Basic por
  defecto. El host puede usar `client_secret_post` solo si el proveedor lo exige y está
  documentado, y el SDK lo marca como compatibilidad heredada.
- En el flujo nativo de NeoLists, la app Android ejecuta la autorización en Custom Tabs con PKCE
  y loopback; el backend recibe `code` + `code_verifier` y llama a
  `exchange_code`/`validate_id_token` sin secreto. El SDK no guarda el estado de la app ni crea
  su sesión: NeoLists conserva su identidad local y enlaza `(issuer, sub)`.

## Obtención y renovación de credenciales

- **Refresh rotatorio:** cada uso devuelve un refresh nuevo; el host reemplaza el anterior de
  forma atómica en su almacén. Un rechazo del token endpoint devuelve
  `Authentication(TokenRejected)`; un fallo de red/transporte devuelve `Transport`. En ambos
  casos el host debe revocar su sesión local. No se reintenta el refresh automáticamente para
  evitar reutilización.
- **Concurrencia:** `neosdk-oidc` implementa single-flight por refresh token para que dos
  peticiones concurrentes con el mismo refresh compartan una sola llamada al proveedor. NeoID
  revoca la familia si detecta reutilización secuencial.
- **Access token:** vida por defecto 600 s; el SDK expone `expires_in` y el host calcula
  `expires_at` y renueva con margen configurable (por ejemplo 60 s) antes de usarlo.
- **ID token:** se valida al canjear y al recibir uno nuevo en refresh. En refresh el `nonce`
  puede no venir; si viene, debe coincidir con el original. Si el host no aporta el nonce
  esperado, un ID token de refresh que contenga `nonce` se rechaza fail-closed. Un refresh sin
  `id_token` degrada la assurance a neutra (`identity_from_userinfo`); el host conserva la
  assurance previa si su política de step-up lo requiere.
- **UserInfo:** se usa para obtener permisos/membresía vigentes y detectar revocación; no se usa
  el access token contra APIs de negocio de NeoID (esas exigen cookie de sesión/membresía).
- **Tokens en memoria/servidor:** `TokenSet` usa `SecretString`; el host cifra los tokens en su
  almacén (PostgreSQL con AES-256-GCM, Tink/Keystore en Android, etc.). El SDK aporta
  `TokenCipher` opcional, no un almacén.
- **Logout y revocación:** `revoke_refresh(refresh_token)` llama a `/oauth2/revoke` con autenticación de
  cliente; `end_session_url(id_token_hint)` construye `/oauth2/logout` con
  `post_logout_redirect_uri` registrado. El host borra su sesión local aunque NeoID no esté
  disponible, y conserva el `id_token_hint` solo si su política lo requiere.

## Autorización y permisos

NeoID calcula permisos efectivos por aplicación (`<app>.<resource>.<action>`) a partir de roles,
grupos, política de acceso y scopes permitidos al cliente. El SDK:

- Expone un `Principal`/`NeoIdIdentity` normalizado con `subject`, organización (id + slug),
  `permissions`, `aal`, `amr`, `auth_time` y `sid`.
- Comprueba permiso exacto (`has_permission`/`require_permission`) y ámbito de organización
  (`ensure_organization`) con el `org_id` de la sesión; **nunca** acepta organización desde el
  cuerpo o query.
- Deja en la aplicación el catálogo de permisos, roles, recursos y reglas de step-up de negocio.
  NeoSDK no crea roles ni decide quién es `admin`.
- Trata `org` (slug) como dato informativo; si el host conoce el `organization_id` estable lo
  fija en configuración y el SDK rechaza un token de otra organización, como hace NeoDNS.

Revalidación y vida de sesión son política del host, pero el SDK debe facilitar el patrón:

1. Revalidar UserInfo cada 30–60 s y antes de operaciones sensibles.
2. Si UserInfo devuelve `401`/revocado o cambia `sub`, `org` u `org_id`, el host revoca su sesión
   local y responde 401 distinto de 403.
3. No prolongar la sesión de aplicación solo porque el refresh de NeoID siga vivo: la app decide
   idle/expiración absoluta.

## Comunicación segura entre servicios

Estado actual de NeoID:

- **No** hay `client_credentials`, introspección de tokens, tokens de servicio ni device code en
  0.x; el perfil OIDC lo declara fuera de alcance y el SDK solo expone `client_credentials()` como
  `Unsupported` explícito; el resto no se implementa y discovery rechaza response/grant types no
  soportados.
- El flujo soportado es delegado de usuario (Authorization Code + PKCE) y refresh.
- La rotación de clientes y su deshabilitación no tienen aún API (NeoID #205); se opera con
  cliente nuevo + SQL documentado en NeoHub.

Decisión de NeoSDK:

- No inventar autenticación máquina-a-máquina con secretos compartidos, JWT propios o
  impersonación. Las operaciones que requieran credenciales de servicio devuelven
  `SdkError::Unsupported { capability: "client_credentials" }` hasta que NeoID ofrezca un
  mecanismo estándar (client credentials con audiencia, DPoP/mTLS o equivalente) y se apruebe un
  ADR.
- Mientras tanto, las llamadas a NeoServer desde una aplicación usan el token delegado del
  usuario cuando el caso de uso lo permite, con alcance de organización/permisos de la aplicación.
- Para clientes OIDC adicionales (por ejemplo GitHub en NeoStore), `neosdk-oidc` permite
  configurar otro issuer sin aplicar el perfil `neosdk-neoid`; el host decide cómo mapear sus
  identidades. No se mezclan proveedores en una misma sesión sin política explícita.

## Carencias y compatibilidad

| Carencia de NeoID | Efecto en el SDK | Respuesta del SDK |
|---|---|---|
| Sin `client_credentials`/introspección | Sin llamadas máquina-a-máquina estándar | Error `Unsupported`; no simular |
| Sin API de ciclo de vida de clientes (#205) | Rotación manual | Documentar y soportar configuración de nuevo `client_id`/secreto sin cambios de código |
| Multi-organización en una app limitada (#208) | Una app sirve a una organización | Perfil mono-organización con `org_id`; no inventar multi-tenant local |
| Claim `permissions` depende de scopes pedidos | Si no se piden scopes, claim incompleto | Construir scopes desde catálogo de permisos de la app; documentar y testear |
| `max_age`/`prompt` históricamente limitados | Step-up no siempre forzable | El host envía `prompt=login` cuando esté soportado y revalida `auth_time`/`aal`; no asumir disponibilidad |
| `UserInfo` puede omitir `aal`/`amr` | Variación entre versiones | Normalizar solo desde el ID token validado; UserInfo no sobrescribe assurance |

## Pruebas de contrato con NeoID

- OP simulado que emite códigos de un solo uso, valida PKCE, JWKS con rotación de `kid`, nonce,
  audience, expiración, refresh rotatorio con detección de reutilización, revocación, UserInfo y
  logout.
- Casos negativos obligatorios: `state` ausente/reutilizado, `nonce` incorrecto, `aud` incorrecto,
  `iss` incorrecto, alg distinto de RS256, firma manipulada, `kid` desconocido, expiración,
  refresh reutilizado, token revocado en UserInfo, cambio de `sub`/`org`, organization mismatch y
  redirect no registrada.
- Los mismos vectores (`fixtures/neoid/`) se ejecutarán en futuros adaptadores TS/Kotlin.

## Referencias

- [Revisión del ecosistema](ecosystem.md)
- [Arquitectura](../architecture/overview.md)
- [Contratos públicos](../architecture/public-api.md)
- [Modelo de amenazas](../security/threat-model.md)
- NeoID: `docs/security/oidc-profile.md`, `docs/security/controls.md`, issues #205, #208, #209.
- Consumidores piloto: NeoHub (`neohub-identity`, `neosdk::neoid` + `session`) y NeoDNS
  (`neodns-auth`, migrado en 0.3.0 manteniendo su tabla de sesiones y cookies configurables).
