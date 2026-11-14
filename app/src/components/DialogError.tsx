export function DialogError({ message }: { message: string | null }) {
  return message ? (
    <p role="alert" className="dg-error">
      {message}
    </p>
  ) : null;
}
