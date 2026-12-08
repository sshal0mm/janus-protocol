/**
 * Shared facts for the legal pages. Fill CONTACT_EMAIL before launch: until then the pages
 * point people to the contact details on this site instead of an address.
 */
export const LEGAL_UPDATED = 'December 6, 2026';
export const CONTACT_EMAIL = '';
export const contactText = () => (CONTACT_EMAIL ? CONTACT_EMAIL : 'the contact details published on this site');
