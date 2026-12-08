# Deploy a compiled process — 4. Start instances

```sh
bpmnkit profile create local --base-url http://localhost:8080/v2 --auth-type none
bpmnkit process-instance create -p local --data '{"processDefinitionId":"order","variables":{"orderId":"o-1"}}'
```

Workers use `@bpmnkit/worker-client` (or any C8 REST worker) against the same address:

```js
const client = createWorkerClient({ address: "http://localhost:8080" })
for await (const job of client.poll("charge-payment")) await job.complete({ charged: true })
```

Publish messages with `POST /v2/messages/publication` and complete user tasks with
`POST /v2/user-tasks/search` then `POST /v2/user-tasks/{key}/completion`.


## Limits

No auth and no tenants (put the platform's auth in front), JSON-file state on a volume, one replica per
partition, gRPC is not served.

---
Source: https://bpmnkit.com/docs/guides/deploy-compiled-process
