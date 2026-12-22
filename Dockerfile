# Plume's MCP server over stdio, from the latest release's static Linux binary.
#   docker build -t plume . && docker run -i --rm plume
# MCP directories (Glama) use this to start the server and list its tools.
FROM alpine:3.20
RUN apk add --no-cache curl \
 && curl -fsSL -o /usr/local/bin/plume https://github.com/ashik112/plume/releases/latest/download/plume-linux-x86_64 \
 && chmod +x /usr/local/bin/plume \
 && plume version
WORKDIR /work
ENTRYPOINT ["plume", "mcp"]
