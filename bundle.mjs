import fs from 'node:fs'
import {Resvg} from '@resvg/resvg-js'
import {buildSync} from 'esbuild'
const read=p=>fs.readFileSync(p,'utf8'),logo=read('ui/logo.svg')
const sizes=[16,24,32,48,64,128,256],header=Buffer.alloc(6+16*sizes.length)
header.writeUInt16LE(1,2);header.writeUInt16LE(sizes.length,4)
let offset=header.length
const pngs=sizes.map((width,i)=>{
 const png=new Resvg(logo,{fitTo:{mode:'width',value:width}}).render().asPng()
 let p=6+i*16;header[p]=header[p+1]=width;header[p+4]=1;header[p+6]=32
 header.writeUInt32LE(png.length,p+8);header.writeUInt32LE(offset,p+12);offset+=png.length
 return png
})
fs.writeFileSync('ui/logo.ico',Buffer.concat([header,...pngs]))
fs.writeFileSync('ui/logo.png',pngs.at(-1))
// Keep the first WebView2 HTML document small. Rust injects the offline editor on first use.
buildSync({entryPoints:['ui/editor.js'],bundle:true,minify:true,outfile:'ui/editor.bundle.js',target:'es2022'})
const js=buildSync({entryPoints:['ui/app.js'],bundle:true,minify:true,write:false}).outputFiles[0].text
const fonts=[400,700].map(weight=>{
 const bytes=fs.readFileSync('node_modules/@fontsource/source-code-pro/files/source-code-pro-latin-'+weight+'-normal.woff2')
 return '@font-face{font-family:"Source Code Pro";font-weight:'+weight+';src:url(data:font/woff2;base64,'+bytes.toString('base64')+') format("woff2")}'
}).join('')
fs.writeFileSync('ui/index.html',`<!doctype html><html lang="zh-CN"><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data:; font-src data:"><title>Only Tunnel</title><style>${fonts}${read('node_modules/@xterm/xterm/css/xterm.css')}${read('ui/style.css')}</style><body><template id="mark">${logo}</template><script>${js.replaceAll(/<\/script/gi,'<\\/script')}</script></body></html>`)
