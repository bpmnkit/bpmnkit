# bpmnkit CLI — Local proxy — Who can use the proxy (2)

To use the proxy from your own web app, allow its origin:

```sh
bpmnkit proxy start --allow-origin https://modeler.example.com
```

To reach the proxy from another machine, which gives that network your credentials and
files, listen on all interfaces and name the host clients use:

```sh
bpmnkit proxy start --host 0.0.0.0 --allow-host devbox.lan
```

---
Source: https://bpmnkit.com/docs/cli/casen
