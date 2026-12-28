import {chromium} from 'playwright-core'
import {pathToFileURL} from 'node:url'
import {resolve} from 'node:path'
import assert from 'node:assert/strict'
const browser=await chromium.launch({channel:'chrome',headless:true})
try{
 const p=await browser.newPage({viewport:{width:1180,height:730}})
 p.setDefaultTimeout(8000)
 const errors=[]
 p.on('pageerror',e=>errors.push(e.message))
 await p.addInitScript({path:resolve('../only-agent-sdk/ui/agent.js')})
 await p.addInitScript(()=>{
   const host={id:'a'.repeat(32),label:'开发环境',user:'demo',address:'192.0.2.1',port:22,secret:'private'}
   const state={hosts:[host],groups:[],terms:[],snippets:[],panes:[],view:{page:'hosts'}}
   let paired=false,task
   window.calls=[]
   window.ipc={postMessage(data){
    const v=JSON.parse(data)
    if(v.bridge==='only-agent/v1'){
     window.calls.push(v)
     let value
     if(v.op==='status')value={source:'only-tunnel',paired,pairing:true,connected:true}
     if(v.op==='pair')value='7022D19B'
     if(v.op==='finish')value=paired=true
     if(v.op==='submit')value=task={id:'task001',input:{prompt:v.prompt},status:'queued'}
     if(v.op==='task')value={...task,status:'completed',result:'**已完成** <img src=x>'}
     setTimeout(()=>window.OnlyAgent.receive(v.seq,{value}),10)
     return
    }
    let result={}
    if(v.name==='app.state')result=state
    if(v.name==='info')result={tools:{},session:'sample',url:'http://127.0.0.1:12345'}
    if(v.name==='app.view')state.view=v.arguments
    if(v.name==='terminal.read')result={text:'',base64:'',cursor:0}
    queueMicrotask(()=>window.reply(v.seq,{ok:true,result}))
   }}
   window.fakeTerminal=()=>{state.terms=[{id:'t1',host:host.id,label:host.label}];state.view={page:'terminal',id:'t1'}}
 })
 await p.goto(pathToFileURL(resolve('ui/index.html')).href)
 const drawer=p.locator('only-agent-panel')
 await p.locator('.hostCard').hover()
 await p.getByTitle('交给 AI 助手').click()
 assert.equal(await drawer.locator('#label').textContent(),'SSH · 开发环境')
 await drawer.getByRole('button',{name:'请求配对'}).click()
 await drawer.getByText('7022D19B').waitFor()
 await drawer.getByText('已连接',{exact:true}).waitFor()
 await drawer.locator('textarea').fill('请检查测试服务')
 await p.keyboard.press('Control+Enter')
 await drawer.locator('.answer strong').waitFor()
 assert.equal(await drawer.locator('img').count(),0)
 const calls=await p.evaluate(()=>window.calls)
 assert.equal(calls.filter(r=>r.op==='submit').length,1)
 assert.deepEqual(calls.find(r=>r.op==='submit').context,{host:'a'.repeat(32)})
 assert(!JSON.stringify(calls).includes('private'))
 await p.screenshot({path:'target/agent-sidebar.png'})
 await drawer.locator('#close').click()
 await p.evaluate(()=>window.fakeTerminal())
 await p.locator('.xterm').waitFor()
 await p.keyboard.press('Control+Shift+J')
 await drawer.locator('#label').waitFor()
 assert(await drawer.evaluate(e=>e.hasAttribute('dark')))
 await drawer.locator('#remove').click()
 await drawer.locator('textarea').fill('只测试文本')
 await drawer.locator('#send').click()
 assert.equal(await p.evaluate(()=>window.calls.filter(v=>v.op==='submit').at(-1).context),null)
 await p.keyboard.press('Escape')
 await drawer.waitFor({state:'hidden'})
 assert.deepEqual(errors,[])
 console.log('Only Tunnel SDK sidebar OK')
}finally{await browser.close()}
