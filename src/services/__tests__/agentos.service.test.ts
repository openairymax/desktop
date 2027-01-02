import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import {
  AgentOSClient,
  TaskStatus,
  MemoryLayer,
  SessionStatus,
  SkillStatus,
} from '../agentos.service';

const mockFetch = vi.fn();

// 构造 JSON-RPC 成功响应
function rpcResult(result: unknown) {
  return { ok: true, json: () => Promise.resolve({ jsonrpc: '2.0', result, id: 1 }) };
}

describe('AgentOSClient Service', () => {
  beforeEach(() => {
    global.fetch = mockFetch;
    localStorage.clear();
  });

  afterEach(() => {
    vi.clearAllMocks();
  });

  describe('Constructor', () => {
    it('creates client with default config', () => {
      const client = new AgentOSClient();
      expect(client.config.endpoint).toBe('http://localhost:2027');
      expect(client.config.timeout).toBe(30000);
    });

    it('creates client with custom config', () => {
      const client = new AgentOSClient({
        endpoint: 'http://custom:2027',
        apiKey: 'test-key',
        timeout: 5000,
      });
      expect(client.config.endpoint).toBe('http://custom:2027');
      expect(client.config.apiKey).toBe('test-key');
      expect(client.config.timeout).toBe(5000);
    });

    it('initializes all service instances', () => {
      const client = new AgentOSClient();
      expect(client.tasks).toBeDefined();
      expect(client.memories).toBeDefined();
      expect(client.sessions).toBeDefined();
      expect(client.skills).toBeDefined();
      expect(client.agents).toBeDefined();
    });
  });

  describe('updateConfig', () => {
    it('updates configuration and persists to localStorage', () => {
      const client = new AgentOSClient();
      client.updateConfig({
        endpoint: 'http://new-endpoint:3000',
        apiKey: 'new-key',
      });

      expect(client.config.endpoint).toBe('http://new-endpoint:3000');
      expect(client.config.apiKey).toBe('new-key');
      expect(localStorage.getItem('agentos-endpoint')).toBe('http://new-endpoint:3000');
      expect(localStorage.getItem('agentos-api-key')).toBeNull();
      expect(client.config.apiKey).toBe('new-key');
    });
  });

  describe('TaskService', () => {
    it('submits a task via sched.dag_submit', async () => {
      const client = new AgentOSClient();
      mockFetch.mockResolvedValueOnce(rpcResult({ dag_id: 'task-123' }));

      const task = await client.tasks.submit('Test task');

      expect(task.id).toBe('task-123');
      expect(task.description).toBe('Test task');
      expect(task.status).toBe(TaskStatus.PENDING);
      expect(mockFetch).toHaveBeenCalledTimes(1);
      const url = mockFetch.mock.calls[0][0];
      expect(url).toContain('/api/');
      const body = JSON.parse(mockFetch.mock.calls[0][1].body);
      expect(body.method).toBe('sched.dag_submit');
      expect(body.params.dag.nodes[0].goal).toBe('Test task');
    });

    it('throws error for empty task description', async () => {
      const client = new AgentOSClient();

      await expect(client.tasks.submit('')).rejects.toThrow('任务描述 不能为空');
    });

    it('lists tasks via sched.get_stats', async () => {
      const client = new AgentOSClient();
      mockFetch.mockResolvedValueOnce(
        rpcResult({
          tasks: [
            { id: '1', description: 'Task 1', status: 'completed', priority: 1 },
            { id: '2', description: 'Task 2', status: 'pending', priority: 2 },
          ],
        }),
      );

      const tasks = await client.tasks.list();

      expect(tasks).toHaveLength(2);
      expect(tasks[0].id).toBe('1');
      expect(tasks[1].status).toBe(TaskStatus.PENDING);
      const body = JSON.parse(mockFetch.mock.calls[0][1].body);
      expect(body.method).toBe('sched.get_stats');
    });

    it('gets task by ID via sched.dag_status', async () => {
      const client = new AgentOSClient();
      mockFetch.mockResolvedValueOnce(
        rpcResult({ id: 'task-456', description: 'Get task', status: 'running', priority: 5 }),
      );

      const task = await client.tasks.get('task-456');

      expect(task.id).toBe('task-456');
      expect(task.status).toBe(TaskStatus.RUNNING);
      const body = JSON.parse(mockFetch.mock.calls[0][1].body);
      expect(body.method).toBe('sched.dag_status');
      expect(body.params.dag_id).toBe('task-456');
    });

    it('cancels a task via sched.dag_cancel', async () => {
      const client = new AgentOSClient();
      mockFetch.mockResolvedValueOnce(rpcResult({}));

      await client.tasks.cancel('task-789');

      const body = JSON.parse(mockFetch.mock.calls[0][1].body);
      expect(body.method).toBe('sched.dag_cancel');
      expect(body.params.dag_id).toBe('task-789');
    });

    it('deletes a task (falls back to dag_cancel)', async () => {
      const client = new AgentOSClient();
      mockFetch.mockResolvedValueOnce(rpcResult({}));

      await client.tasks.delete('task-999');

      const body = JSON.parse(mockFetch.mock.calls[0][1].body);
      expect(body.method).toBe('sched.dag_cancel');
      expect(body.params.dag_id).toBe('task-999');
    });
  });

  describe('MemoryService', () => {
    it('writes memory via mem.write with data and record_id', async () => {
      const client = new AgentOSClient();
      mockFetch.mockResolvedValueOnce(rpcResult({ record_id: 'mem-1' }));

      const memory = await client.memories.write('Test memory', MemoryLayer.L2);

      expect(memory.id).toBe('mem-1');
      expect(memory.content).toBe('Test memory');
      expect(memory.layer).toBe(MemoryLayer.L2);
      const body = JSON.parse(mockFetch.mock.calls[0][1].body);
      expect(body.method).toBe('mem.write');
      expect(body.params.data).toBe('Test memory');
      expect(body.params.content).toBeUndefined();
      expect(body.params.metadata.layer).toBe('L2');
    });

    it('rejects mem.write response without record_id', async () => {
      const client = new AgentOSClient();
      mockFetch.mockResolvedValueOnce(rpcResult({ id: 'old-shape' }));

      await expect(client.memories.write('Test', MemoryLayer.L1)).rejects.toThrow('record_id');
    });

    it('searches via mem.search then hydrates each mem.get record', async () => {
      const client = new AgentOSClient();
      mockFetch
        .mockResolvedValueOnce(
          rpcResult({ results: [{ record_id: 'm1', score: 0.95 }, { record_id: 'm2', score: 0.85 }] }),
        )
        .mockResolvedValueOnce(rpcResult({ data: 'Memory about AI', metadata: '{"layer":"L1"}' }))
        .mockResolvedValueOnce(rpcResult({ data: 'Another memory', metadata: '{"layer":"L2"}' }));

      const result = await client.memories.search('AI', 10);

      expect(result.memories).toHaveLength(2);
      expect(result.memories[0].content).toBe('Memory about AI');
      expect(result.memories[0].score).toBe(0.95);
      expect(result.memories[1].layer).toBe(MemoryLayer.L2);
      expect(result.total).toBe(2);
      expect(result.query).toBe('AI');
      expect(result.topK).toBe(10);
      const searchBody = JSON.parse(mockFetch.mock.calls[0][1].body);
      expect(searchBody.method).toBe('mem.search');
      expect(searchBody.params.limit).toBe(10);
      expect(searchBody.params.top_k).toBeUndefined();
      const getBody = JSON.parse(mockFetch.mock.calls[1][1].body);
      expect(getBody.method).toBe('mem.get');
      expect(getBody.params.record_id).toBe('m1');
    });

    it('lists memories via mem.recent records', async () => {
      const client = new AgentOSClient();
      mockFetch.mockResolvedValueOnce(
        rpcResult({
          records: [
            { record_id: 'm1', created_at: 1700000000, data: 'First', metadata: '{"layer":"L3"}' },
          ],
          total: 1,
        }),
      );

      const rows = await client.memories.list();

      expect(rows).toHaveLength(1);
      expect(rows[0].id).toBe('m1');
      expect(rows[0].layer).toBe(MemoryLayer.L3);
      const body = JSON.parse(mockFetch.mock.calls[0][1].body);
      expect(body.method).toBe('mem.recent');
      expect(typeof body.params.limit).toBe('number');
    });

    it('deletes memory via mem.delete with record_id', async () => {
      const client = new AgentOSClient();
      mockFetch.mockResolvedValueOnce(rpcResult({ deleted: true }));

      await client.memories.delete('mem-delete');

      const body = JSON.parse(mockFetch.mock.calls[0][1].body);
      expect(body.method).toBe('mem.delete');
      expect(body.params.record_id).toBe('mem-delete');
      expect(body.params.id).toBeUndefined();
    });

    it('rejects unconfirmed mem.delete response', async () => {
      const client = new AgentOSClient();
      mockFetch.mockResolvedValueOnce(rpcResult({}));

      await expect(client.memories.delete('mem-delete')).rejects.toThrow('未确认删除');
    });

    it('throws error for empty memory content', async () => {
      const client = new AgentOSClient();

      await expect(client.memories.write('', MemoryLayer.L1)).rejects.toThrow('记忆内容 不能为空');
    });
  });

  describe('SessionService', () => {
    it('creates session locally and writes session memory via mem.write', async () => {
      const client = new AgentOSClient();
      mockFetch.mockResolvedValueOnce(rpcResult({ record_id: 'session-record' }));

      const session = await client.sessions.create('user-123');

      expect(session.id).toContain('session-');
      expect(session.userId).toBe('user-123');
      expect(session.status).toBe(SessionStatus.ACTIVE);
      const body = JSON.parse(mockFetch.mock.calls[0][1].body);
      expect(body.method).toBe('mem.write');
      expect(body.params.data).toContain('会话创建');
      expect(body.params.metadata.session_id).toBe(session.id);
    });

    it('lists sessions from localStorage', async () => {
      const client = new AgentOSClient();
      // create 写 mem.write（第 0 次调用），list 调 mem.recent（第 1 次调用），各 mock 一次
      mockFetch.mockResolvedValueOnce(rpcResult({ record_id: 'session-record' }));
      mockFetch.mockResolvedValueOnce(rpcResult({ records: [] }));
      await client.sessions.create('u1');

      const sessions = await client.sessions.list();

      expect(sessions.length).toBeGreaterThanOrEqual(1);
      const body = JSON.parse(mockFetch.mock.calls[1][1].body);
      expect(body.method).toBe('mem.recent');
    });

    it('closes session locally', async () => {
      const client = new AgentOSClient();
      mockFetch.mockResolvedValue(rpcResult({}));
      const session = await client.sessions.create('u-close');

      await client.sessions.close(session.id);

      const loaded = await client.sessions.get(session.id);
      expect(loaded.status).toBe(SessionStatus.INACTIVE);
    });
  });

  describe('SkillService', () => {
    it('loads skill via plugin.load', async () => {
      const client = new AgentOSClient();
      mockFetch.mockResolvedValueOnce(rpcResult({ name: 'Test Skill', version: '1.0.0' }));

      const skill = await client.skills.load('skill-1');

      expect(skill.id).toBe('skill-1');
      expect(skill.name).toBe('Test Skill');
      expect(skill.version).toBe('1.0.0');
      expect(skill.status).toBe(SkillStatus.ACTIVE);
      const body = JSON.parse(mockFetch.mock.calls[0][1].body);
      expect(body.method).toBe('plugin.load');
      expect(body.params.name).toBe('skill-1');
    });

    it('executes skill via plugin.execute with name and input string', async () => {
      const client = new AgentOSClient();
      mockFetch.mockResolvedValueOnce(rpcResult({ output: 'done' }));

      const result = await client.skills.execute('skill-exec', { param: 'value' });

      expect(result.success).toBe(true);
      expect(result.output).toBe('done');
      const body = JSON.parse(mockFetch.mock.calls[0][1].body);
      expect(body.method).toBe('plugin.execute');
      expect(body.params.name).toBe('skill-exec');
      expect(JSON.parse(body.params.input)).toEqual({ param: 'value' });
      expect(body.params.params).toBeUndefined();
    });

    it('rejects plugin.execute without output string', async () => {
      const client = new AgentOSClient();
      mockFetch.mockResolvedValueOnce(rpcResult({ success: true }));

      await expect(client.skills.execute('skill-exec', {})).rejects.toThrow('output');
    });

    it('lists skills from plugin.list object plugins field', async () => {
      const client = new AgentOSClient();
      mockFetch.mockResolvedValueOnce(
        rpcResult({ plugins: ['file_read', { name: 'shell', description: 'run' }], total: 2 }),
      );

      const skills = await client.skills.list();

      expect(skills).toHaveLength(2);
      expect(skills[0].name).toBe('file_read');
      expect(skills[1].description).toBe('run');
      const body = JSON.parse(mockFetch.mock.calls[0][1].body);
      expect(body.method).toBe('plugin.list');
    });

    it('rejects plugin.list without plugins array', async () => {
      const client = new AgentOSClient();
      mockFetch.mockResolvedValueOnce(rpcResult([]));

      await expect(client.skills.list()).rejects.toThrow('plugins');
    });

    it('registers new skill (falls back to plugin.load)', async () => {
      const client = new AgentOSClient();
      mockFetch.mockResolvedValueOnce(rpcResult({}));

      const skill = await client.skills.register('New Skill', 'A new test skill');

      expect(skill.name).toBe('New Skill');
      expect(skill.description).toBe('A new test skill');
      const body = JSON.parse(mockFetch.mock.calls[0][1].body);
      expect(body.method).toBe('plugin.load');
    });

    it('unloads skill via plugin.unload', async () => {
      const client = new AgentOSClient();
      mockFetch.mockResolvedValueOnce(rpcResult({}));

      await client.skills.unload('skill-unload');

      const body = JSON.parse(mockFetch.mock.calls[0][1].body);
      expect(body.method).toBe('plugin.unload');
      expect(body.params.name).toBe('skill-unload');
    });
  });

  describe('AgentService', () => {
    it('lists agents via a2a.discover_agents', async () => {
      const client = new AgentOSClient();
      mockFetch.mockResolvedValueOnce(
        rpcResult({
          agents: [
            { agent_id: 'a1', name: 'Agent 1', status: 'running' },
            { agent_id: 'a2', name: 'Agent 2', status: 'idle' },
          ],
        }),
      );

      const agents = await client.agents.list();

      expect(agents).toHaveLength(2);
      expect(agents[0].name).toBe('Agent 1');
      const body = JSON.parse(mockFetch.mock.calls[0][1].body);
      expect(body.method).toBe('a2a.discover_agents');
    });

    it('spawns new agent via a2a.register_agent', async () => {
      const client = new AgentOSClient();
      mockFetch.mockResolvedValueOnce(rpcResult({ agent_id: 'new-agent', name: 'New Agent' }));

      const agent = await client.agents.spawn('New Agent');

      expect(agent.id).toBe('new-agent');
      expect(agent.name).toBe('New Agent');
      const body = JSON.parse(mockFetch.mock.calls[0][1].body);
      expect(body.method).toBe('a2a.register_agent');
      expect(body.params.name).toBe('New Agent');
      expect(typeof body.params.id).toBe('string');
      expect(body.params.id.length).toBeGreaterThan(0);
    });

    it('preserves caller-provided agent id and rejects blank names', async () => {
      const client = new AgentOSClient();
      mockFetch.mockResolvedValueOnce(rpcResult({ agent_id: 'agent-fixed' }));
      await client.agents.spawn(' Worker ', { id: 'agent-fixed' });
      const body = JSON.parse(mockFetch.mock.calls[0][1].body);
      expect(body.params.id).toBe('agent-fixed');
      expect(body.params.name).toBe('Worker');
      await expect(client.agents.spawn('   ')).rejects.toThrow('Agent名称 不能为空');
    });

    it('invokes agent via agent.run', async () => {
      const client = new AgentOSClient();
      mockFetch.mockResolvedValueOnce(rpcResult({ output: 'hello from agent' }));

      const output = await client.agents.invoke('agent-a', 'hi');

      expect(output).toBe('hello from agent');
      const body = JSON.parse(mockFetch.mock.calls[0][1].body);
      expect(body.method).toBe('agent.run');
      expect(body.params.prompt).toBe('hi');
    });

    it('maps unified tokens object {input,output,total} to usage', async () => {
      const client = new AgentOSClient();
      mockFetch.mockResolvedValueOnce(
        rpcResult({ output: 'hi', tokens: { input: 12, output: 3, total: 15 } }),
      );

      const detail = await client.agents.invokeDetailed('agent-a', 'hi');

      expect(detail.usage).toEqual({ promptTokens: 12, completionTokens: 3, totalTokens: 15 });
    });

    it('keeps zero-valued tokens instead of reporting undefined', async () => {
      const client = new AgentOSClient();
      mockFetch.mockResolvedValueOnce(
        rpcResult({ output: 'hi', tokens: { input: 0, output: 0, total: 0 } }),
      );

      const detail = await client.agents.invokeDetailed('agent-a', 'hi');

      expect(detail.usage).toEqual({ promptTokens: 0, completionTokens: 0, totalTokens: 0 });
    });

    it('terminates agent via a2a.unregister_agent', async () => {
      const client = new AgentOSClient();
      mockFetch.mockResolvedValueOnce(rpcResult({}));

      await client.agents.terminate('agent-term');

      const body = JSON.parse(mockFetch.mock.calls[0][1].body);
      expect(body.method).toBe('a2a.unregister_agent');
      expect(body.params.agent_id).toBe('agent-term');
    });
  });

  describe('Health & Metrics', () => {
    it('returns health status via info.health', async () => {
      const client = new AgentOSClient();
      mockFetch.mockResolvedValueOnce(
        rpcResult({
          status: 'healthy',
          version: '1.0.0',
          uptime: 3600,
          timestamp: '2024-01-01T00:00:00Z',
        }),
      );

      const health = await client.health();

      expect(health.status).toBe('healthy');
      expect(health.version).toBe('1.0.0');
      expect(health.uptime).toBe(3600);
      const body = JSON.parse(mockFetch.mock.calls[0][1].body);
      expect(body.method).toBe('info.health');
    });

    it('returns unreachable status on fetch failure', async () => {
      const client = new AgentOSClient();
      mockFetch.mockRejectedValueOnce(new Error('Network error'));

      const health = await client.health();

      expect(health.status).toBe('unreachable');
    });

    it('returns metrics data aggregated from gateway stats', async () => {
      const client = new AgentOSClient();
      // metrics() 并行调用 info.get_stats / sched.get_stats / mem.count / info.system
      mockFetch.mockImplementation((_url: unknown, init: RequestInit) => {
        const body = JSON.parse(String(init.body));
        switch (body.method) {
          case 'info.get_stats':
            return Promise.resolve(
              rpcResult({ tasks_total: 100, tasks_completed: 80, tasks_failed: 10, cpu_usage: 65, memory_usage: 1024 }),
            );
          case 'sched.get_stats':
            return Promise.resolve(rpcResult({ total: 100, completed: 80, failed: 10 }));
          case 'mem.count':
            return Promise.resolve(rpcResult({ count: 50 }));
          case 'info.system':
            return Promise.resolve(
              rpcResult({ cpu: { usage_percent: 65 }, memory: { used_percent: 1024 } }),
            );
          default:
            return Promise.resolve(rpcResult({}));
        }
      });

      const metrics = await client.metrics();

      expect(metrics.tasksTotal).toBe(100);
      expect(metrics.tasksCompleted).toBe(80);
      expect(metrics.cpuUsage).toBe(65);
      expect(metrics.memoryUsage).toBe(1024);
      expect(metrics.memoriesTotal).toBe(50);
    });

    it('returns zero metrics on failure', async () => {
      const client = new AgentOSClient();
      mockFetch.mockRejectedValue(new Error('Network error'));

      const metrics = await client.metrics();

      expect(metrics.tasksTotal).toBe(0);
      expect(metrics.cpuUsage).toBe(0);
    });
  });

  describe('Error Handling', () => {
    it('handles HTTP error responses', async () => {
      const client = new AgentOSClient();
      mockFetch.mockResolvedValueOnce({
        ok: false,
        status: 500,
        statusText: 'Internal Server Error',
        text: () => Promise.resolve('Server error details'),
      });

      await expect(client.tasks.submit('Test')).rejects.toThrow('AgentOS Gateway error 500');
    });

    it('handles JSON-RPC error responses', async () => {
      const client = new AgentOSClient();
      mockFetch.mockResolvedValueOnce({
        ok: true,
        json: () =>
          Promise.resolve({
            jsonrpc: '2.0',
            error: { code: -32601, message: 'Method not found' },
            id: 1,
          }),
      });

      await expect(client.tasks.submit('Test')).rejects.toThrow(
        "Gateway method 'sched.dag_submit' error: Method not found (code -32601)",
      );
    });

    it('handles request timeout', async () => {
      const client = new AgentOSClient({ timeout: 1 });
      mockFetch.mockImplementationOnce(
        () =>
          new Promise((_, reject) =>
            setTimeout(() => reject(new DOMException('', 'AbortError')), 10),
          ),
      );

      await expect(client.tasks.list()).rejects.toThrow('Request timeout after 1ms');
    });
  });
});
