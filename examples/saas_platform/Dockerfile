FROM debian:bookworm-slim
WORKDIR /app
COPY target/saas_platform /usr/local/bin/saas_platform
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/saas_platform"]
