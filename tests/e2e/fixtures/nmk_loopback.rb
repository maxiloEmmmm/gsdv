#!/usr/bin/env ruby
# Serve deterministic model replies for the installed interactive CLIs. Example: send a probe -> terminal displays its receipt.
require 'webrick'
require 'json'
# Encode the minimum Responses API / Messages API stream for an assistant reply.
# Example: claude, "receipt" -> message_start ... message_stop SSE frames.
def reply_stream(client, receipt)
  events = if client == 'claude'
    message = {id: 'msg_probe', type: 'message', role: 'assistant', model: 'claude-sonnet-4-6',
               content: [], stop_reason: nil, usage: {input_tokens: 5, output_tokens: 1}}
    [['message_start', {message: message}],
     ['content_block_start', {index: 0, content_block: {type: 'text', text: ''}}],
     ['content_block_delta', {index: 0, delta: {type: 'text_delta', text: receipt}}],
     ['content_block_stop', {index: 0}],
     ['message_delta', {delta: {stop_reason: 'end_turn', stop_sequence: nil}, usage: {output_tokens: 1}}],
     ['message_stop', {}]]
  else
    response = {id: "resp_#{receipt}", object: 'response', status: 'completed', output: []}
    item = {id: "msg_#{receipt}", type: 'message', role: 'assistant',
            status: 'completed', content: [{type: 'output_text', text: receipt}]}
    [['response.created', {response: response.merge(status: 'in_progress')}],
     ['response.output_item.added', {output_index: 0, item: item.merge(status: 'in_progress', content: [])}],
     ['response.output_text.delta', {item_id: item[:id], output_index: 0, content_index: 0, delta: receipt}],
     ['response.output_item.done', {output_index: 0, item: item}],
     ['response.completed', {response: response.merge(output: [item])}]]
  end
  events.map { |name, data| "event: #{name}\ndata: #{JSON.generate(data.merge(type: name))}\n\n" }.join
end

root = ARGV.fetch(0)
server = WEBrick::HTTPServer.new(BindAddress:'127.0.0.1', Port:0, AccessLog:[], Logger:WEBrick::Log.new(File::NULL))
server.mount_proc('/') do |req,res|
  client = case req.path
           when '/v1/responses', '/next/v1/responses' then 'codex'
           when '/v1/messages' then 'claude'
           end
  unless client
    res.status=404
    next
  end
  body=JSON.parse(req.body)
  inputs=body.fetch('messages') { body.fetch('input',[]) }
  user_text=Array(inputs).select { |m| m.is_a?(Hash) && m['role']=='user' }.map { |m| m['content'] }.to_json
  # Multi-line texts reach the agent as `消息在 <path>`: read them as the model would.
  user_text += user_text.scan(%r{/[^\s"\\]+\.agent\.md}).uniq.map { |path| File.read(path) rescue '' }.join("\n")
  if (manager=user_text[/NMK recovery for (m\d+)/,1])
    File.open(File.join(root,'manager-recoveries'),'a') { |f| f.puts manager }
  end
  if user_text.include?('Outdated manager queue sentinel')
    File.write(File.join(root,'stale-manager-message'),'delivered')
  end
  File.open(File.join(root,'launch-requests'),'a') do |f|
    f.puts({path:req.path, model:body['model'], effort:body.dig('reasoning','effort'),
      service_tier:body['service_tier']}.to_json)
  end
  # gsdv's note to a node whose turn a settings change cut off, as Claude received it.
  if client == 'claude' && user_text.include?('上一轮因这个节点的设置变更')
    File.write(File.join(root,'claude-settings-note'),'delivered')
  end
  is_probe=user_text.include?('Check local workspace')
  File.open(File.join(root,'requests.log'),'a') { |f| f.puts client if is_probe }
  # Long enough to time the busy animations in the open terminal, then again in the graph.
  sleep 4.5 if client == 'codex' && user_text.include?('Check local workspace animation')
  # A turn still running when the test switches the node's agent; the switch ends it.
  sleep 30 if client == 'codex' && user_text.include?('Check local workspace before switching')
  res['Content-Type']='text/event-stream'
  receipt = is_probe ? 'Workspace verified locally.' : 'Ready.'
  receipt = 'Resumed workspace verified.' if client == 'codex' && user_text.include?('Check local workspace after resume')
  receipt = 'Startup line answered.' if client == 'codex' && user_text.include?('Check local workspace during startup')
  res.body=reply_stream(client,receipt)
end
File.write(File.join(root,'port'),server.config[:Port].to_s)
trap('TERM') { server.shutdown }
server.start
