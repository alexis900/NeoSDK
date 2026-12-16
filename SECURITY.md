# Seguridad

NeoSDK maneja credenciales, tokens y decisiones de autorización en aplicaciones del ecosistema
Neo. Los problemas de seguridad se tratan con prioridad.

## Reportar una vulnerabilidad

No abras una issue pública con detalles explotables. Usa el reporte privado de
GitHub Security Advisories del repositorio (`Security` → `Report a vulnerability`) o contacta
directamente con el responsable del ecosistema Neo por el canal privado habitual.

Incluye, si es posible:

- versión afectada y consumidor (NeoHub, NeoDNS, NeoStore, NeoLists, ejemplo);
- descripción del impacto y pasos de reproducción mínimos;
- si afecta a validación de tokens, PKCE, JWKS, cookies/CSRF, TLS, redacción o dependencias;
- sugerencia de mitigación si la tienes.

No incluyas tokens, secretos, datos personales ni credenciales reales en el reporte.

## Alcance

- **En alcance:** código y documentación de NeoSDK, fixtures y ejemplos, flujos de integración
  con NeoID/NeoServer descritos por el SDK.
- **Fuera de alcance:** vulnerabilidades de NeoID, NeoServer, NeoUI o de las aplicaciones
  consumidoras por sí mismas; repórtalas a su proyecto correspondiente. Una mala integración de un
  consumidor que el SDK no puede evitar también puede reportarse aquí si afecta a la guía.

## Expectativas

- Confirmación de recepción y evaluación inicial en un plazo razonable.
- Coordinación de la divulgación y del parche; se publicará un aviso y una versión corregida
  cuando corresponda.
- Los parches de seguridad se aplican primero a la última versión soportada y se documentan en
  `CHANGELOG.md` sin detalles explotables hasta la divulgación coordinada.

## Prácticas del proyecto

Consulta [docs/security/threat-model.md](docs/security/threat-model.md) y
[docs/security/controls.md](docs/security/controls.md). No se commitearán secretos, claves,
certificados reales ni `.env`; los fixtures usan material de prueba ficticio.
