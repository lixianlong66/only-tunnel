import config from './appearance.json'
import {createElement,Palette,Minus,Plus,Check,RotateCcw,X} from 'lucide'

function element(parent,tag,cls='',label=''){
 const node=document.createElement(tag)
 node.className=cls
 node.textContent=label
 parent.append(node)
 return node
}
function tool(parent,icon,title,run){
 const button=element(parent,'button','appearanceTool')
 button.title=title
 button.setAttribute('aria-label',title)
 button.append(createElement(icon,{width:16,height:16}))
 button.onclick=run
 return button
}
function availableFonts(){
 const ctx=document.createElement('canvas').getContext('2d')
 const width=f=>{ctx.font='20px '+f;return ctx.measureText('iiWW 0000 ABC').width}
 return config.fonts.filter(name=>name==='Source Code Pro'||['serif','sans-serif'].some(f=>width('"'+name+'",'+f)!==width(f)))
}

export function appearanceController(terms,call,toast){
 let prefs={...config.defaults},pending=0,queue=Promise.resolve(),version=0
 let drawer,trigger,visible=false,refresh,fail=false
 const fonts=availableFonts()
 function options(){
  const [background,foreground,selectionBackground,red,green,yellow,blue,magenta,cyan]=config.themes[prefs.theme]
  const light=parseInt(background.slice(1,3),16)>160
  return {...prefs,fontFamily:JSON.stringify(prefs.fontFamily)+', "Cascadia Mono", Consolas, monospace',
   theme:{background,foreground,selectionBackground,cursor:foreground,cursorAccent:background,
    red,green,yellow,blue,magenta,cyan,brightRed:red,brightGreen:green,brightYellow:yellow,
    brightBlue:blue,brightMagenta:magenta,brightCyan:cyan,white:light?'#667080':'#dce2eb',
    brightWhite:light?'#404858':'#ffffff',brightBlack:light?'#595f66':'#8991a6'}}
 }
 function fit(){
  for(const t of terms.values())if(t.node.isConnected&&t.node.clientWidth){
   t.fit.fit()
   t.term.refresh(0,t.term.rows-1)
  }
 }
 function apply(){
  const opts=options()
  document.documentElement.style.setProperty('--terminal-bg',opts.theme.background)
  for(const {term} of terms.values())term.options={...opts}
  requestAnimationFrame(fit)
  refresh?.()
 }
 function receive(saved,ticket){
  if(!saved||pending||ticket!==version)return
  if(Object.keys(config.defaults).some(k=>prefs[k]!==saved[k])){
   prefs={...saved};apply()
  }
 }
 function change(patch){
  prefs=patch.reset?{...config.defaults}:{...prefs,...patch}
  version++;pending++;fail=false
  apply()
  // Serialize partial updates so fast clicks cannot reorder writes.
  queue=queue.then(()=>call('appearance.set',patch))
   .catch(e=>{fail=true;toast('保存外观失败：'+e.message,true)})
   .finally(()=>{pending--;version++;refresh?.()})
 }
 function toggle(show){
  visible=show
  trigger?.setAttribute('aria-pressed',String(visible))
  if(!drawer)return
  drawer.hidden=!visible
  if(!show)for(const t of terms.values())if(t.node.isConnected)t.term.focus()
  requestAnimationFrame(fit)
 }
 function control(parent,active){
  trigger=null;drawer=null;refresh=null
  if(!active){visible=false;return}
  trigger=tool(parent,Palette,'终端外观',()=>toggle(!visible))
  trigger.classList.add('appearanceToggle')
  trigger.setAttribute('aria-pressed',String(visible))
 }
 function mount(split){
  drawer=element(split,'div','appearanceDrawer')
  drawer.hidden=!visible
  const head=element(drawer,'div','appearanceHead')
  element(head,'strong','','终端外观')
  const saved=element(head,'span')
  tool(head,RotateCcw,'恢复默认设置',()=>change({reset:true}))
  tool(head,X,'关闭外观设置',()=>toggle(false))
  const form=element(drawer,'div','appearanceForm')
  function row(title){
   const r=element(form,'div','appearanceRow')
   element(r,'span','',title)
   return r
  }
  const font=element(row('字体'),'select')
  font.setAttribute('aria-label','终端字体')
  for(const f of fonts)font.add(new Option(f,f))
  font.onchange=()=>change({fontFamily:font.value})
  const steppers=[]
  function stepper(label,key,step,min,max){
   const r=row(label)
   const value=()=>Math.max(min,Math.min(max,Number(input.value)||prefs[key]))
   const update=n=>change({[key]:Number(Math.max(min,Math.min(max,n)).toFixed(2))})
   const minus=tool(r,Minus,'减小'+label,()=>update(prefs[key]-step))
   const input=element(r,'input')
   input.type='number';input.min=min;input.max=max;input.step=key==='fontSize'?1:0.01
   input.setAttribute('aria-label',label)
   input.oninput=()=>{if(input.value&&input.validity.valid)update(value())}
   input.onchange=()=>{input.value=prefs[key]}
   input.onkeydown=e=>{if(e.key==='Enter')input.blur()}
   const plus=tool(r,Plus,'增大'+label,()=>update(prefs[key]+step))
   steppers.push(()=>{if(document.activeElement!==input)input.value=prefs[key];minus.disabled=prefs[key]<=min;plus.disabled=prefs[key]>=max})
  }
  stepper('字号','fontSize',1,9,40)
  stepper('行高','lineHeight',0.05,1,2)
  const cursor=row('光标')
  const shape=element(cursor,'select')
  shape.setAttribute('aria-label','光标样式')
  for(const [id,label] of [['block','方块'],['bar','竖线'],['underline','下划线']])shape.add(new Option(label,id))
  shape.onchange=()=>change({cursorStyle:shape.value})
  const label=element(cursor,'label')
  const blink=element(label,'input');blink.type='checkbox'
  label.append('闪烁')
  blink.onchange=()=>change({cursorBlink:blink.checked})
  element(drawer,'div','themeHeading','配色主题')
  const list=element(drawer,'div','themes')
  const choices=[]
  for(const [name,colors] of Object.entries(config.themes)){
   const item=element(list,'button','themeOption')
   const sample=element(item,'span','themeSample')
   sample.style.background=colors[0]
   for(const [index,width] of [[1,85],[6,52],[4,30],[1,73]]){
    const line=element(sample,'span')
    line.style.background=colors[index];line.style.width=width+'%'
   }
   element(item,'span','',name)
   item.append(createElement(Check,{width:16,height:16}))
   item.onclick=()=>change({theme:name})
   choices.push(()=>item.setAttribute('aria-pressed',String(prefs.theme===name)))
  }
  refresh=()=>{
   if(!Array.from(font.options).some(o=>o.value===prefs.fontFamily))font.add(new Option(prefs.fontFamily,prefs.fontFamily))
   font.value=prefs.fontFamily;shape.value=prefs.cursorStyle;blink.checked=prefs.cursorBlink
   for(const update of [...choices,...steppers])update()
   saved.textContent=fail?'保存失败':pending?'保存中…':'已自动保存'
  }
  refresh()
  drawer.onkeydown=e=>{if(e.key==='Escape')toggle(false)}
 }
 function hide(){if(visible)toggle(false)}
 return {control,mount,hide,options,receive,ticket:()=>version,ready:()=>queue}
}
