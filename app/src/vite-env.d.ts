/// <reference types="vite/client" />

declare module 'virtual:glidebox-locale-keys' {
  const url: string | null;
  export default url;
}

declare module 'virtual:glidebox-bootstrap-copy' {
  const copy: Record<string, {title:string;loading:string;error:string;retry:string;dir:'rtl'|'ltr'}>;
  export default copy;
}
