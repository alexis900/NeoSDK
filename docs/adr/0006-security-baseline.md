# ADR-0006: Línea base de seguridad

- **Estado:** Aceptado
- **Fecha:** 2026-12-16
- **Decisores:** Responsable de arquitectura del ecosistema Neo

## Contexto

El SDK maneja tokens, secretos de cliente, cookies y decisiones de autorización en varias
aplicaciones. Los clientes existentes tienen diferencias peligrosas: opciones `insecure_tls`,
almacenamiento en claro de `id_token`, formatos de cifrado propios y validaciones JOSE distintas.
Centralizar exige una línea base única más estricta que no se relaje por comodidad.

## Decisión

1. **TLS estricto**: HTTPS obligatorio; `rustls`; sin opción para desactivar verificación; CA
   interna solo como raíz PEM explícita. HTTP loopback solo en desarrollo explícito.
2. **OIDC seguro**: PKCE S256 obligatorio, `state`/`nonce` CSPRNG de un solo uso, `alg=RS256`,
   JWKS del issuer, `iss`/`aud`/`exp`/`iat` con skew ≤60 s, rechazo de `jku`/`x5u`, refresco único
   de JWKS ante `kid` desconocido.
3. **Sesión de aplicación**: cookie `__Host-` `HttpOnly` `Secure` `SameSite=Lax` en producción,
   CSRF de doble envío + `Origin` exacto, token opaco 256 bits con hash SHA-256 en el host,
   cifrado AES-256-GCM + HKDF-SHA-256 con AAD y formato versionado. El host posee el almacén.
4. **Secretos**: `SecretString` sin `Display` y redactado en `Debug`; prohibido en logs, errores,
   URLs, `localStorage` y repositorio. Tokens en móvil solo con Keystore/Tink del host; en servidor
   cifrados en el almacén del host.
5. **Fallo cerrado** ante configuración inválida, error criptográfico, token no verificable o
   capacidad ausente; `Unsupported` explícito para lo que NeoID/NeoServer no ofrecen.
6. **Sin primitivas criptográficas propias** ni `unsafe`; dependencias mínimas y auditadas con
   `cargo deny`; lockfile y CI con permisos mínimos.
7. **Controles y pruebas negativas** de `docs/security/controls.md` son obligatorios para
   cualquier cambio de seguridad.

## Consecuencias

- Los consumidores deben adaptarse (por ejemplo dejar de ofrecer TLS inseguro o guardar tokens en
  claro); el SDK no acepta atajos de compatibilidad inseguros.
- La revisión de seguridad es parte del PR cuando se toca OIDC, criptografía, cookies, TLS o
  dependencias.
- Los riesgos residuales de cada host (p. ej. `id_token` en claro para logout en NeoLists) se
  documentan en la aplicación, no se perpetúan en el SDK.

## Referencias

- [Modelo de amenazas](../security/threat-model.md)
- [Controles de seguridad](../security/controls.md)
- [Desarrollo](../development.md)
