# ADR-0004: Integración con NeoID como consumidor OIDC/OAuth 2.0

- **Estado:** Aceptado
- **Fecha:** 2026-12-16
- **Decisores:** Responsable de arquitectura del ecosistema Neo

## Contexto

NeoID expone OpenID Connect/OAuth 2.0: Authorization Code + PKCE S256 obligatorio, IDs/claims de
aplicación, JWKS, UserInfo, revocación y logout RP-initiated. No ofrece `client_credentials`,
introspección, device code ni API de ciclo de vida de clientes. NeoHub, NeoDNS, NeoStore y
NeoLists necesitan consumirlo de forma segura; NeoLists además usa identidad local propia y
NeoID opcional con cliente público desde Android.

## Decisión

1. NeoSDK consume NeoID por su contrato público OIDC/OAuth 2.0; **no** replica identidades,
   usuarios, roles, organizaciones ni emisión de tokens.
2. `neosdk-oidc` es genérico (sirve para NeoID y, si se configura, otro OP como GitHub OIDC en
   NeoStore); `neosdk-neoid` añade el perfil: `neoid_organization`, organización estable por
   `org_id`, permisos de aplicación, claims `aal`/`amr`/`auth_time`/`sid` y logout.
3. Se soportan clientes confidenciales (`client_secret_basic` por defecto, `client_secret_post`
   legado si el host lo justifica) y clientes públicos sin secreto con PKCE (flujo nativo/backend
   de NeoLists). Los secretos de clientes confidenciales solo viven en backend.
4. PKCE S256, `state` y `nonce` son obligatorios. La validación de ID token exige RS256, JWKS del
   issuer, `iss` exacto, `aud` con `client_id`, `exp`/`iat` con skew ≤60 s y `nonce`; ignora
   `jku`/`x5u` y refresca JWKS una vez ante `kid` desconocido.
5. El `org_id` de la sesión es la fuente de verdad del ámbito; el slug `org` es informativo. El
   SDK nunca acepta organización desde cuerpo/query.
6. El SDK no persiste tokens ni sesiones: devuelve `SecretString`/material al host, que cifra sus
   tokens y decide cookies, CSRF, idle/absoluta y revalidación UserInfo.
7. Refresh rotatorio: el SDK no reintenta automáticamente; un fallo o reutilización revoca la
   sesión local del host. Se ofrece serialización/single-flight para evitar dobles refresh.
8. Las capacidades ausentes en NeoID devuelven `Unsupported`; no se simula autenticación
   máquina-a-máquina ni se comparten secretos entre aplicaciones.

## Consecuencias

- NeoID sigue siendo la única autoridad; las aplicaciones no ganan tablas ni lógica de identidad
  propias por usar el SDK.
- NeoLists puede usar el módulo OIDC público sin adoptar una sesión de servidor con cookie ni
  modificar su identidad local.
- Las carencias de NeoID (#205 ciclo de vida, #208 multi-org, G4 servicios) se documentan y
  quedan aisladas detrás de errores/configuración explícita.
- Los cambios del perfil OIDC de NeoID se absorben en `neosdk-neoid` con tests de conformidad.

## Referencias

- [Integración con NeoID](../integrations/neoid.md)
- [Modelo de amenazas](../security/threat-model.md)
- [Controles de seguridad](../security/controls.md)
- NeoID: `docs/security/oidc-profile.md`, issues #205, #208, #209.
