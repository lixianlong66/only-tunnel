import {basicSetup} from 'codemirror'
import {EditorState, Compartment, Prec} from '@codemirror/state'
import {EditorView, keymap} from '@codemirror/view'
import {StreamLanguage} from '@codemirror/language'
import {indentWithTab, undo, redo} from '@codemirror/commands'
import {openSearchPanel, closeSearchPanel, search} from '@codemirror/search'
import {oneDark} from '@codemirror/theme-one-dark'
import {yaml} from '@codemirror/lang-yaml'
import {json} from '@codemirror/lang-json'
import {javascript} from '@codemirror/lang-javascript'
import {html} from '@codemirror/lang-html'
import {css} from '@codemirror/lang-css'
import {python} from '@codemirror/lang-python'
import {xml} from '@codemirror/lang-xml'
import {sql} from '@codemirror/lang-sql'
import {markdown} from '@codemirror/lang-markdown'
import {java} from '@codemirror/lang-java'
import {shell} from '@codemirror/legacy-modes/mode/shell'
import {powerShell} from '@codemirror/legacy-modes/mode/powershell'
import {properties} from '@codemirror/legacy-modes/mode/properties'
import {toml} from '@codemirror/legacy-modes/mode/toml'
import {nginx} from '@codemirror/legacy-modes/mode/nginx'
import {dockerFile} from '@codemirror/legacy-modes/mode/dockerfile'
import {format} from 'prettier/standalone'
import yamlPlugin from 'prettier/plugins/yaml'
import estree from 'prettier/plugins/estree'
import babel from 'prettier/plugins/babel'
import typescript from 'prettier/plugins/typescript'
import postcss from 'prettier/plugins/postcss'
import htmlPlugin from 'prettier/plugins/html'
import mdPlugin from 'prettier/plugins/markdown'
import {createElement, FileCode, Save, X, Search, Replace, Braces, Minus, Maximize, Undo2, Redo2, WrapText} from 'lucide'

const plugins=[yamlPlugin,estree,babel,typescript,postcss,htmlPlugin,mdPlugin]
const legacy=mode=>()=>StreamLanguage.define(mode)
const modes=[
 ['纯文本',/\.txt$/,()=>[]],
 ['YAML',/\.ya?ml$/,yaml,'yaml'],
 ['JSON',/\.json$/,json,'json'],
 ['JSONC',/\.jsonc$/,json,'jsonc'],
 ['JavaScript',/\.[cm]?jsx?$/,()=>javascript({jsx:true}),'babel'],
 ['TypeScript',/\.[cm]?tsx?$/,()=>javascript({typescript:true,jsx:true}),'typescript'],
 ['HTML',/\.html?$/,html,'html'],
 ['CSS',/\.css$/,css,'css'],
 ['SCSS',/\.scss$/,css,'scss'],
 ['Markdown',/\.(md|markdown)$/,markdown,'markdown'],
 ['Shell',/(\.(sh|bash|zsh|bashrc|zshrc|profile)|^profile)$/,legacy(shell)],
 ['PowerShell',/\.(ps1|psm1)$/,legacy(powerShell)],
 ['Python',/\.py$/,python], ['Java',/\.java$/,java], ['SQL',/\.sql$/,sql],
 ['XML',/\.(xml|svg|xsd)$/,xml], ['TOML',/\.toml$/,legacy(toml)],
 ['Nginx',/^nginx\.conf$/,legacy(nginx)],
 ['配置文件',/\.(ini|properties|cfg|conf|env)(\..+)?$/,legacy(properties)],
 ['Dockerfile',/^dockerfile(\..+)?$/,legacy(dockerFile)]
]
const phrases={Find:'查找',Replace:'替换为',next:'下一个',previous:'上一个',all:'全选','match case':'区分大小写',regexp:'正则表达式','by word':'全字匹配',replace:'替换','replace all':'全部替换',close:'关闭','Go to line':'跳转到行',go:'跳转'}
function node(tag,parent,cls='',text=''){
 const el=document.createElement(tag)
 el.className=cls;el.textContent=text;parent.append(el)
 return el
}
function button(parent,icon,title,run,label=''){
 const b=node('button',parent)
 b.title=title;b.setAttribute('aria-label',title)
 b.append(createElement(icon,{width:16,height:16,'stroke-width':1.7}))
 if(label)b.append(label)
 b.onclick=run
 return b
}
function open({file,text,readonly='',archiveName,folder,host,write,clipboard,copyOnSelect,minimized,key,focusSSH}){
 const d=node('dialog',document.body,'remoteEditor')
 d.setAttribute('aria-label','远程文件')
 const top=node('div',d,'editorBar')
 top.append(createElement(FileCode,{width:18,height:18}))
 const path=node('div',top,'editorPath',host+'  ·  '+folder.replace(/\/$/,'')+'/')
 path.title=path.textContent
 const name=node(file?'strong':'input',top,'editorName',file?.name)
 if(!file){name.placeholder='新文件名，例如 config.yaml';name.autocomplete='off'}
 const dot=node('span',top,'unsaved','●')
 const large=text.length>4*1024*1024
 if(readonly)node('span',top,'readonlyNote','只读').title=readonly
 const area=node('div',d,'codeArea')
 const bottom=node('div',d,'editorStatus')
 const msg=node('span',bottom,'grow')
 const position=node('span',bottom)
 const bom=text.startsWith('\uFEFF')?'\uFEFF':''
 const eol=text.includes('\r\n')?'\r\n':'\n'
 node('span',bottom,'','UTF-8'+(bom?' BOM':'')+'　'+(eol==='\n'?'LF':'CRLF'))
 const type=node('select',bottom)
 type.setAttribute('aria-label','语言模式')
 modes.forEach(([label],i)=>type.add(new Option(label,String(i))))
 const lang=new Compartment(),wrap=new Compartment()
 let original=file?text:undefined,saved,busy=false,action='',timer
 const filename=()=>file?.name??name.value.trim()
 const dirty=()=>!view.state.doc.eq(saved)
 function report(message='',error=false){
  msg.textContent=message;msg.title=message;msg.classList.toggle('problem',error)
 }
 function status(){
  const {head}=view.state.selection.main,line=view.state.doc.lineAt(head)
  position.textContent='行 '+line.number+'，列 '+(head-line.from+1)+'　共 '+view.state.doc.lines+' 行'
  dot.hidden=!dirty()
  saveButton.disabled=!!readonly||busy||(original!==undefined&&!dirty())
 }
 function find(replace){
  openSearchPanel(view)
  const input=area.querySelector(replace?'input[name=replace]':'input[name=search]')
  input?.focus();input?.select()
 }
 async function beautify(){
  const parser=modes[type.selectedIndex][3]
  if(!parser||busy||readonly)return
  const doc=view.state.doc
  busy=true;status()
  try{
   const result=await format(doc.toString(),{parser,plugins,tabWidth:2,printWidth:100,endOfLine:'lf'})
   if(!d.open||doc!==view.state.doc)return
   if(result!==doc.toString())view.dispatch({changes:{from:0,to:doc.length,insert:result}})
   report('已格式化，可按 Ctrl+Z 撤销')
   view.focus()
  }catch(e){report('格式化失败 · '+e.message,true)}
  finally{busy=false;status()}
 }
 const confirmLine=node('div',d,'editorConfirm')
 const question=node('span',confirmLine,'grow')
 const output=node('input',confirmLine)
 output.setAttribute('aria-label','同目录新包文件名')
 const cancel=node('button',confirmLine,'','取消')
 const accept=node('button',confirmLine)
 function reset(){action='';confirmLine.hidden=true}
 reset()
 cancel.onclick=()=>{reset();view.focus()}
 function ask(kind){
  action=kind;confirmLine.hidden=false
  question.textContent=kind==='close'?'放弃未保存的修改？':'确认写回 '+host+' 上的 '+(file?.path||filename())+'？'
  output.hidden=!archiveName||kind==='close'
  if(!output.hidden){
   question.textContent='保留原包，另存到同一目录'
   output.value=archiveName.replace(/(\.tar\.gz|\.[^.]+)$/i,(_,ext)=>'.edited-'+Date.now()+ext)
  }
  question.title=question.textContent
  accept.textContent=kind==='close'?'放弃修改':archiveName?'另存新包':'确认写入'
  accept.focus()
 }
 function destroy(){
  clearTimeout(timer)
  d.close();view.destroy();d.remove()
 }
 function minimize(){
  if(busy)return
  reset()
  const {scrollTop,scrollLeft}=view.scrollDOM
  const title=filename()||'新文件'
  const restore=button(minimized(),FileCode,'恢复编辑器 · '+host+' · '+title,()=>{
   restore.remove()
   d.showModal()
   view.focus();view.requestMeasure()
   requestAnimationFrame(()=>{
    view.scrollDOM.scrollTop=scrollTop;view.scrollDOM.scrollLeft=scrollLeft
   })
  })
  restore.dataset.key=key
  if(dirty())node('span',restore,'unsaved','●')
  node('span',restore,'draftTitle',title)
  d.close();focusSSH()
  restore.scrollIntoView({block:'nearest',inline:'nearest'})
 }
 function close(){
  if(busy)return
  if(dirty())ask('close');else destroy()
 }
 function save(){
  if(busy||saveButton.disabled)return
  if(!filename()||/[/\\\0]/.test(filename())||['.','..'].includes(filename())){
   report('请输入有效文件名',true);name.focus();return
  }
  if(original===undefined)commit()
  else ask('save')
 }
 accept.onclick=()=>{if(action==='close')destroy();else commit()}
 async function commit(){
  if(busy||readonly)return
  if(archiveName&&(!output.value.trim()||output.value.trim()===archiveName||/[/\\\0]/.test(output.value))){
   report('请输入同目录下的新包文件名',true);output.focus();return
  }
  reset()
  const doc=view.state.doc,data=bom+doc.toString().replaceAll('\n',eol)
  if(new TextEncoder().encode(data).length>32*1024*1024){report('超过 32 MiB，请使用文件上传',true);return}
  busy=true;status();report('正在写入远端…')
  if(!file)name.readOnly=true
  try{
   const result=await write(filename(),data,original,output.value.trim())
   saved=doc;original=data
   report(dirty()?'已保存上一版本，仍有新修改':result||'已保存到远端')
  }catch(e){report(e.message,true);if(!file&&original===undefined)name.readOnly=false}
  finally{busy=false;status();view.focus()}
 }
 button(top,Undo2,'撤销 Ctrl+Z',()=>{undo(view);view.focus()})
 button(top,Redo2,'重做 Ctrl+Y',()=>{redo(view);view.focus()})
 button(top,Search,'查找 Ctrl+F',()=>find(false))
 button(top,Replace,'替换 Ctrl+H',()=>find(true))
 const wrapping=button(top,WrapText,'自动换行',()=>{
  const enabled=wrapping.classList.toggle('on')
  view.dispatch({effects:wrap.reconfigure(enabled?EditorView.lineWrapping:[])})
 })
 const pretty=button(top,Braces,'格式化 Shift+Alt+F',beautify,'格式化')
 const saveButton=button(top,Save,'保存 Ctrl+S',save,archiveName?'另存新包':'保存')
 saveButton.className='writeRemote'
 button(top,Minus,'最小化编辑器',minimize)
 button(top,Maximize,'切换全屏',()=>d.classList.toggle('expanded'))
 button(top,X,'关闭编辑器',close)
 d.showModal()
 const view=new EditorView({parent:area,doc:text.slice(bom.length),extensions:[
  EditorState.readOnly.of(!!readonly),EditorView.editable.of(!readonly),
  EditorState.phrases.of(phrases),search({top:true}),basicSetup,oneDark,
  lang.of([]),wrap.of([]),Prec.high(keymap.of([indentWithTab])),
  EditorView.updateListener.of(u=>{
   if(u.docChanged){reset();report()}
   if(u.docChanged||u.selectionSet)status()
  })
 ]})
 saved=view.state.doc
 const selected=()=>view.state.selection.ranges.map(r=>view.state.sliceDoc(r.from,r.to)).filter(Boolean).join('\n')
 copyOnSelect(view.contentDOM,selected,report)
 view.contentDOM.addEventListener('mousedown',e=>{
  if(e.button===2)e.preventDefault()
 },true)
 view.contentDOM.addEventListener('contextmenu',async e=>{
  e.preventDefault();e.stopPropagation()
  if(!e.isTrusted||readonly)return
  try{
   const pos=view.posAtCoords({x:e.clientX,y:e.clientY})
   if(view.state.selection.main.empty&&pos!=null)view.dispatch({selection:{anchor:pos}})
   view.focus()
   const {doc,selection}=view.state
   const data=await clipboard.read()
   if(!d.open||!data||doc!==view.state.doc||!selection.eq(view.state.selection))return
   view.dispatch({...view.state.replaceSelection(data),scrollIntoView:true,userEvent:'input.paste'})
  }catch(err){report(err.message,true)}
 },true)
 function language(){
  const [, ,extension,parser]=modes[type.selectedIndex]
  pretty.disabled=!!readonly||!parser
  pretty.title=parser?'格式化 Shift+Alt+F':'当前语言仅提供编辑和查找替换'
  view.dispatch({effects:lang.reconfigure(extension())})
 }
 function detect(){
  const idx=modes.findIndex(([,re])=>re.test(filename().toLowerCase()))
  type.selectedIndex=large||readonly.startsWith('二进制')?0:Math.max(0,idx);language()
 }
 type.onchange=()=>{language();view.focus()}
 name.oninput=()=>{clearTimeout(timer);timer=setTimeout(detect,160)}
 detect();status()
 if(readonly)report(readonly)
 else if(large)report('大文件默认使用纯文本，可在右侧切换语言')
 else if(archiveName)report('编辑后另存新包，原归档保持不变')
 d.oncancel=e=>{e.preventDefault();if(action)cancel.click();else if(!closeSearchPanel(view))close()}
 d.addEventListener('keydown',e=>{
  const key=e.key.toLowerCase()
  if(e.ctrlKey&&['s','h','f'].includes(key)){
   e.preventDefault();e.stopPropagation()
   if(key==='s')save();else find(key==='h')
  }else if(e.altKey&&e.shiftKey&&key==='f'){e.preventDefault();beautify()}
  else if(key==='escape'&&(action||area.querySelector('.cm-search'))){
   e.preventDefault();e.stopPropagation()
   if(action)cancel.click();else closeSearchPanel(view)
  }
 },true)

 if(file)view.focus();else name.focus()
}
window.editorLoaded(open)
