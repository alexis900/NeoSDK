# Modelo de amenazas

Activos: credenciales y tokens de usuario, secretos de clientes OAuth, sesiones de aplicación,
metadatos de identidad (PII), integridad de decisiones de autorización, disponibilidad de las
aplicaciones consumidoras y cadena de suministro del SDK.

Actores: usuario legítimo, miembro sin permisos, atacante en red local/Internet, aplicación
comprometida del ecosistema, atacante con acceso a un dispositivo móvil, desarrollador que
integra el SDK con errores y proveedor/dependencia comprometida.

| # | Amenaza | Impacto | Mitigación |
|---|---|---|---|
| T1 | Interceptación de tokens/código por red o logs | Alto | TLS obligatorio con verificación estricta; sin opción TLS inseguro; redacción de `SecretString`; prohibido loguear cabeceras `Authorization`/`Cookie`, tokens o códigos; límites de respuesta |
| T2 | Robo de cookie/sesión de aplicación | Alto | En producción cookie `__Host-` `Secure` `HttpOnly` `SameSite=Lax`, rotación al login, idle/absoluta; CSRF de doble envío + `Origin` estricto; logout local y upstream |
| T3 | CSRF en mutaciones | Medio | `SameSite=Lax`, `Origin` exacto, token CSRF comparado en tiempo constante y ligado a la sesión; nunca `*` con credenciales |
| T4 | ID token falsificado, alg confusion, audiencia/issuer incorrectos | Alto | `alg` exactamente RS256; `kid` de JWKS del issuer configurado; `iss` exacto; `aud` contiene `client_id`; `exp`/`iat` con skew ≤60 s; `nonce` exacto; rechazo de `jku`/`x5u` |
| T5 | Envenenamiento de JWKS o clave retirada | Alto | HTTPS al issuer; no confiar en URLs del token; TTL de caché; refresco único ante `kid` desconocido; rechazo si persiste ausente; sin claves `alg=none`/HS256 |
| T6 | Replay de `state`/`code`/`nonce` | Alto | `state` y `nonce` aleatorios (≥256 bits en CSPRNG), `state` de un solo uso y TTL corto en el host; PKCE S256 obligatorio; código de un solo uso en NeoID |
| T7 | Reutilización de refresh token o doble refresh concurrente | Alto | Single-flight/serialización; rotación atómica en almacén del host; fallo o rechazo revoca sesión local; no reintentar refresh automáticamente |
| T8 | Escalada o cruce de organización por parámetro del cliente | Alto | `org_id` de la sesión validado contra el esperado; nunca aceptar `organization_id` de cuerpo/query; permisos comprobados por el host con catálogo propio |
| T9 | Open redirect o rebote a URI no registrada | Medio | Redirect/post-logout exactos y validados; `return_to` solo rutas relativas internas allowlisted; no aceptar `Location` arbitrario del proveedor |
| T10 | SSRF al seguir URLs controladas por usuario/proveedor | Alto | OIDC no sigue redirects HTTP; URLs de avatar (si se añaden) restringidas al origen del issuer con allowlist, tipo/magic bytes y tamaño máximo; nunca URL libre del usuario |
| T11 | Fuga de secretos en configuración, errores o `Debug` | Alto | `SecretString` sin `Display`; configuración validada sin imprimir valores; errores sin cuerpo del proveedor ni tokens; secretos fuera del repo y proporcionados por el host (env/`_FILE`/gestor) |
| T12 | Compromiso de almacenamiento local móvil | Medio | El SDK no persiste tokens; adaptadores/guías usan Keystore/Tink/DataStore con `allowBackup=false`; sesión de servidor cifrada con AES-256-GCM/HKDF y AAD |
| T13 | TLS inseguro o CA interna mal gestionada | Alto | CA adicional solo como PEM raíz explícita; nunca `danger_accept_invalid_certs`; entorno de desarrollo con loopback HTTP explícito y documentado, nunca en producción |
| T14 | DoS por respuestas enormes, timeouts o reintentos infinitos | Medio | Límites de tamaño y tiempo, reintentos acotados con jitter solo en idempotentes, `Retry-After` respetado, sin bucles infinitos |
| T15 | Dependencia vulnerable o maliciosa | Alto | Dependencias mínimas y mantenidas, lockfile, `cargo deny`, auditoría de avisos, revisión de nuevas dependencias, sin `unsafe`, builds reproducibles |
| T16 | Aplicación comprometida usa el SDK para acceder a otro producto | Alto | SDK sin credenciales compartidas entre apps; cada app tiene su cliente/issuer/permisos; no hay base de datos ni sesión compartida; ámbito de organización por token |
| T17 | Filtración de PII en logs/diagnóstico | Medio | Logs con IDs estables y no cuerpos completos; integración de logging opt-in; documentación de redacción y tests de no fuga |
| T18 | Manipulación de la cadena de suministro del release | Medio | CI con permisos mínimos, acciones fijadas por SHA, tag verificado (versión y ascendencia a `main`), notas desde CHANGELOG y release solo desde CI |

## Fuera de amenazas (responsabilidad del host o de otro producto)

- Comprometer NeoID o la clave de firma de tokens: NeoID es la raíz de confianza.
- Robo de contraseña/MFA del usuario en NeoID.
- Comprometer el servidor de la aplicación o su base de datos.
- Ataques de denegación de servicio a nivel de red.
- Seguridad de la interfaz de usuario (XSS/DOM) más allá de las cookies/CSRF que el SDK ayude a
  construir; la UI es de NeoUI y de cada aplicación.
- Comprometer el dispositivo con root/jailbreak y Keystore desbloqueado.

## Principios de diseño de seguridad

1. **Fallo cerrado** ante configuración inválida, token no verificable, capacidad ausente o error
   criptográfico.
2. **Mínimo privilegio** en scopes, tokens y dependencias; cada app solicita solo sus permisos.
3. **Sin primitivas criptográficas propias**; se usan crates mantenidas y se testean los flujos
   completos, no se escribe RSA/AES desde cero.
4. **Sin secretos en tránsito por logs/errores/respuestas**; los valores sensibles solo se
   exponen en el punto de uso.
5. **Defensa en profundidad en el host**: aunque el SDK valide, el host debe comprobar sesión,
   permiso y ámbito antes de cada operación de negocio.
