FROM python:3.14-trixie

WORKDIR /irec

ENV PYTHONUNBUFFERED=1

COPY requirements.txt .
COPY src/irec.proto src/.

RUN pip install --no-cache-dir -r requirements.txt

RUN python -m grpc_tools.protoc \
    -I./ \
    --python_out=. \
    --pyi_out=. \
    --grpc_python_out=. \
    src/irec.proto

COPY src/ src/
COPY model/ model/
COPY config.json .

CMD ["python", "-m", "src"]
