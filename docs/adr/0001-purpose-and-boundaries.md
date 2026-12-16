# ADR-0001: Propósito y límites de NeoSDK

- **Estado:** Aceptado
- **Fecha:** 2026-12-16
- **Decisores:** Responsable de arquitectura del ecosistema Neo

## Contexto

NeoHub, NeoDNS, NeoStore y NeoLists implementan por separado OIDC/OAuth 2.0 contra NeoID,
validación de tokens/JWKS, cifrado de secretos, sesiones/CSRF, errores y clientes HTTP propios.
Cada copia tiene diferencias de seguridad y mantenimiento (por ejemplo TLS inseguro configurable
en dos clientes, `id_token` en claro en NeoLists, cookies/HMAC/CSRF distintos). A la vez, cada
producto tiene dominio, identidad local, sincronización y UI propios que no deben unificarse.

## Decisión

NeoSDK es una **biblioteca de integración de build-time**, no un servicio ni una plataforma:

1. Centraliza primitivas compartidas: OIDC/NeoID, cliente HTTP, configuración/errores, redacción
   y primitivas opcionales de sesión/CSRF. Solo se extraen capacidades usadas por al menos dos
   consumidores reales o primitivas de seguridad aisladas.
2. NeoID sigue siendo la única autoridad de identidad y permisos; cada aplicación sigue siendo la
   autoridad de autorización sobre sus recursos.
3. Cada aplicación conserva su almacén de sesión/usuarios/datos, su interfaz y su despliegue.
4. NeoServer es una dependencia opcional; ninguna aplicación necesita NeoSDK para funcionar si
   no usa las integraciones que lo requieren. NeoReader permanece autónomo.
5. Quedan fuera: proveedor de identidad, usuarios/roles propios, sesiones compartidas, gateway,
   proxy, UI, motor de sync/offline, bus de eventos y webhooks.

## Consecuencias

- Una aplicación nueva reutiliza protocolo y seguridad sin adoptar el dominio de otra.
- Los consumidores pueden integrar el SDK de forma incremental (primero OIDC/HTTP, después
  sesión o NeoServer).
- Un fallo de NeoSDK es un fallo de compilación o de la función que lo usa, nunca un punto único
  de fallo de runtime.
- Cualquier petición de añadir dominio de una aplicación al SDK se rechaza salvo ADR con dos
  consumidores reales.

## Referencias

- [Propósito](../purpose.md)
- [Revisión del ecosistema](../integrations/ecosystem.md)
- [Arquitectura](../architecture/overview.md)
